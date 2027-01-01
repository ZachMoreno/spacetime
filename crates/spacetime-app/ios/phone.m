// What iPhones do differently: permissions, their cameras, and sharing the
// sound hardware with phone calls. The other half is `src/ios.rs`.
//
// Built with modules, so the frameworks imported here are linked by themselves.

@import Accelerate;
@import AVFoundation;
@import UIKit;
@import VideoToolbox;

#include <libkern/OSByteOrder.h>
#include <signal.h>
#include <stdatomic.h>
#include <unistd.h>

static const int kFPS = 30;
static const int kSmallSize = 640;  // Of the longer side.

/// Front cameras first, since this is for talking to people.
__unused static NSArray<AVCaptureDevice *> *cameras(void) {
  NSMutableArray *found = [NSMutableArray array];
  for (NSNumber *side in @[ @(AVCaptureDevicePositionFront), @(AVCaptureDevicePositionBack) ]) {
    AVCaptureDevice *camera =
        [AVCaptureDevice defaultDeviceWithDeviceType:AVCaptureDeviceTypeBuiltInWideAngleCamera
                                           mediaType:AVMediaTypeVideo
                                            position:side.integerValue];
    if (camera) [found addObject:camera];
  }
  return found;
}

__unused static NSString *nameOf(AVCaptureDevice *camera) {
  return camera.position == AVCaptureDevicePositionFront ? @"Front camera" : @"Back camera";
}

static NSArray<NSString *> *cameraNames(void) {
#if TARGET_OS_SIMULATOR
  return @[ @"Simulated camera" ];
#else
  NSMutableArray *names = [NSMutableArray array];
  for (AVCaptureDevice *camera in cameras()) [names addObject:nameOf(camera)];
  return names;
#endif
}

/// An open camera, speaking the protocol documented in spacetime-session's `camera.rs`.
///
/// Its pictures are shown at a small size for as long as it's open, and encoded by the phone's
/// hardware only while recording. Everything not said to be otherwise runs on `queue`.
@interface PhoneCamera : NSObject <AVCaptureVideoDataOutputSampleBufferDelegate>
@end

@implementation PhoneCamera {
  dispatch_queue_t _queue, _previewQueue;
  AVCaptureSession *_session;
  AVCaptureDevice *_device;
  AVCaptureConnection *_connection;
  NSObject *_rotation;  // AVCaptureDeviceRotationCoordinator, from iOS 17.
  _Atomic int _turn;
  _Atomic BOOL _previewing;
  VTCompressionSessionRef _encoder;
  int _width, _height;
  BOOL _recording, _closed, _wantKeyframe;
  BOOL _described;  // Used by the encoder's callback, except while no frames are pending.
  int _output, _commands;
  NSLock *_writing;
}

- (instancetype)initWithOutput:(int)output commands:(int)commands {
  self = [super init];
  _queue = dispatch_queue_create("camera", DISPATCH_QUEUE_SERIAL);
  _previewQueue = dispatch_queue_create("preview", DISPATCH_QUEUE_SERIAL);
  _output = output;
  _commands = commands;
  _writing = [NSLock new];
  return self;
}

- (void)startWithIndex:(int)index {
  // This thread keeps the camera alive until the other end closes, which is how it's closed.
  [NSThread detachNewThreadWithBlock:^{
    [self obey];
  }];
  dispatch_async(_queue, ^{
    [self open:index];
  });
}

- (void)obey {
  char command;
  while (true) {
    ssize_t n = read(_commands, &command, 1);
    if (n < 0 && errno == EINTR) continue;
    if (n <= 0) break;
    dispatch_sync(_queue, ^{
      if (command == 'r') [self record];
      if (command == 's') [self stopRecording];
    });
  }
  dispatch_sync(_queue, ^{
    [self close];
  });
  dispatch_sync(_previewQueue, ^{
                });
  close(_output);
  close(_commands);
}

// MARK: Messages. From any thread.

- (void)writeAll:(const void *)bytes length:(size_t)length {
  const char *at = bytes;
  while (length > 0) {
    ssize_t n = write(_output, at, length);
    if (n < 0 && errno == EINTR) continue;
    if (n <= 0) return;  // Nobody is listening any more; `obey` is about to find out too.
    at += n;
    length -= n;
  }
}

- (void)send:(char)tag data:(NSData *)body {
  uint8_t head[5] = {tag};
  OSWriteBigInt32(head, 1, (uint32_t)body.length);
  [_writing lock];
  [self writeAll:head length:sizeof head];
  [self writeAll:body.bytes length:body.length];
  [_writing unlock];
}

- (void)fail:(NSString *)why {
  if (_closed) return;
  NSLog(@"camera: %@", why);
  [self send:'X' data:[why dataUsingEncoding:NSUTF8StringEncoding]];
  [self close];
}

- (void)close {
  if (_closed) return;
  _closed = YES;
  [NSNotificationCenter.defaultCenter removeObserver:self];
  [self dropEncoder];
  [_session stopRunning];
}

// MARK: The camera

- (void)open:(int)index {
  if (_closed) return;
#if TARGET_OS_SIMULATOR
  return [self simulate:index];
#endif
  if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo] !=
      AVAuthorizationStatusAuthorized) {
    return [self fail:@"Spacetime isn't allowed to use the camera. Allow it in Settings."];
  }
  NSArray<AVCaptureDevice *> *all = cameras();
  NSUInteger which = index < 0 ? 0 : index;
  if (which >= all.count) return [self fail:@"There is no such camera."];
  _device = all[which];

  NSError *error;
  AVCaptureDeviceInput *input = [AVCaptureDeviceInput deviceInputWithDevice:_device error:&error];
  if (!input) return [self fail:error.localizedDescription];
  _session = [AVCaptureSession new];
  // The microphone is someone else's business, and HDR isn't wanted.
  _session.automaticallyConfiguresApplicationAudioSession = NO;
  _session.automaticallyConfiguresCaptureDeviceForWideColor = NO;
  AVCaptureVideoDataOutput *frames = [AVCaptureVideoDataOutput new];
  frames.videoSettings = @{
    (id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange)
  };
  [frames setSampleBufferDelegate:self queue:_queue];

  [_session beginConfiguration];
  BOOL fits = [_session canAddInput:input] && [_session canAddOutput:frames];
  if (fits) {
    [_session addInput:input];
    [_session addOutput:frames];
    for (AVCaptureSessionPreset size in
         @[ AVCaptureSessionPreset1920x1080, AVCaptureSessionPreset1280x720 ]) {
      if (![_session canSetSessionPreset:size]) continue;
      _session.sessionPreset = size;
      break;
    }
    AVCaptureConnection *connection = [frames connectionWithMediaType:AVMediaTypeVideo];
    _connection = connection;
    if (connection.supportsVideoMirroring) {
      connection.automaticallyAdjustsVideoMirroring = NO;
      connection.videoMirrored = NO;
    }
    // Pictures come as the sensor sees them; which way is up is sent along.
    if (@available(iOS 17.0, *)) {
      if ([connection isVideoRotationAngleSupported:0]) connection.videoRotationAngle = 0;
    }
  }
  [_session commitConfiguration];
  if (!fits) return [self fail:@"The camera refused to start."];
  if ([_device lockForConfiguration:nil]) {
    for (AVFrameRateRange *range in _device.activeFormat.videoSupportedFrameRateRanges) {
      if (range.minFrameRate > kFPS || range.maxFrameRate < kFPS) continue;
      _device.activeVideoMinFrameDuration = CMTimeMake(1, kFPS);
      _device.activeVideoMaxFrameDuration = CMTimeMake(1, kFPS);
      break;
    }
    [_device unlockForConfiguration];
  }
  CMVideoDimensions size =
      CMVideoFormatDescriptionGetDimensions(_device.activeFormat.formatDescription);
  _width = size.width;
  _height = size.height;

  // Going to the background only pauses the camera, and iOS resumes it. This is for the rest.
  [NSNotificationCenter.defaultCenter addObserver:self
                                         selector:@selector(broke:)
                                             name:AVCaptureSessionRuntimeErrorNotification
                                           object:_session];
  [self followRotation];
  [_session startRunning];
  [self describe];
}

- (void)describe {
  NSString *about = [NSString
      stringWithFormat:@"{\"width\":%d,\"height\":%d,\"fps\":%d}", _width, _height, kFPS];
  [self send:'I' data:[about dataUsingEncoding:NSUTF8StringEncoding]];
}

#if TARGET_OS_SIMULATOR
/// Simulators have no camera. This is a moving gradient, handled like the real thing.
/// The second, unlisted one is for tests: like an iPhone 17's front camera, its pictures
/// are already upright, whatever its format says.
- (void)simulate:(int)index {
  if (index > 1) return [self fail:@"There is no such camera."];
  _width = 1920;
  _height = 1080;
  _turn = index == 1 ? 0 : 90;
  [self describe];
  [self simulateFrame:0 upright:index == 1];
}

- (void)simulateFrame:(int)n upright:(BOOL)upright {
  if (_closed) return;
  int width = upright ? 1080 : 1920, height = upright ? 1920 : 1080;
  CVPixelBufferRef picture;
  NSDictionary *shared = @{(id)kCVPixelBufferIOSurfacePropertiesKey : @{}};
  if (CVPixelBufferCreate(NULL, width, height, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
                          (__bridge CFDictionaryRef)shared, &picture)) {
    return [self fail:@"No memory for a picture."];
  }
  CVPixelBufferLockBaseAddress(picture, 0);
  for (int plane = 0; plane < 2; plane++) {
    uint8_t *base = CVPixelBufferGetBaseAddressOfPlane(picture, plane);
    size_t stride = CVPixelBufferGetBytesPerRowOfPlane(picture, plane);
    for (int y = 0; y < height >> plane; y++) {
      memset(base + y * stride, plane ? 128 : 16 + (y / 5 + n) % 220, width);
    }
  }
  CVPixelBufferUnlockBaseAddress(picture, 0);
  [self frame:picture at:CMClockGetTime(CMClockGetHostTimeClock())];
  CVPixelBufferRelease(picture);
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / kFPS), _queue, ^{
    [self simulateFrame:n + 1 upright:upright];
  });
}
#endif

- (void)broke:(NSNotification *)note {
  NSError *error = note.userInfo[AVCaptureSessionErrorKey];
  dispatch_async(_queue, ^{
    if (self->_closed) return;
    if (error.code == AVErrorMediaServicesWereReset) {
      [self->_session startRunning];
    } else {
      [self fail:error.localizedDescription ?: @"The camera failed."];
    }
  });
}

/// Keep `_turn`, the clockwise turn that makes the picture upright, up to date.
- (void)followRotation {
  _turn = 90;
  AVCaptureDevice *device = _device;
  dispatch_async(dispatch_get_main_queue(), ^{
    if (@available(iOS 17.0, *)) {
      self->_rotation = [[AVCaptureDeviceRotationCoordinator alloc] initWithDevice:device
                                                                      previewLayer:nil];
    } else {
      [UIDevice.currentDevice beginGeneratingDeviceOrientationNotifications];
    }
    [self checkRotation];
  });
}

/// On the main thread, a few times a second until closed.
- (void)checkRotation {
  __block BOOL closed;
  dispatch_sync(_queue, ^{
    closed = self->_closed;
  });
  if (closed) {
    _rotation = nil;
    return;
  }
  if (@available(iOS 17.0, *)) {
    AVCaptureDeviceRotationCoordinator *it = (AVCaptureDeviceRotationCoordinator *)_rotation;
    // Less whatever turn the pictures come with, should the camera insist on one.
    double turn = it.videoRotationAngleForHorizonLevelCapture - _connection.videoRotationAngle;
    _turn = ((int)lround(turn) % 360 + 360) % 360;
  } else {
    BOOL front = _device.position == AVCaptureDevicePositionFront;
    switch (UIDevice.currentDevice.orientation) {
      case UIDeviceOrientationPortrait: _turn = 90; break;
      case UIDeviceOrientationPortraitUpsideDown: _turn = 270; break;
      case UIDeviceOrientationLandscapeLeft: _turn = front ? 180 : 0; break;
      case UIDeviceOrientationLandscapeRight: _turn = front ? 0 : 180; break;
      default: break;  // Flat on a table: as it was.
    }
  }
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 250 * NSEC_PER_MSEC), dispatch_get_main_queue(),
                 ^{
                   [self checkRotation];
                 });
}

- (void)captureOutput:(AVCaptureOutput *)output
    didOutputSampleBuffer:(CMSampleBufferRef)sample
           fromConnection:(AVCaptureConnection *)connection {
  CVPixelBufferRef picture = CMSampleBufferGetImageBuffer(sample);
  if (picture) [self frame:picture at:CMSampleBufferGetPresentationTimeStamp(sample)];
}

- (void)frame:(CVPixelBufferRef)picture at:(CMTime)when {
  if (_closed) return;
  // Not always as the format says: an iPhone 17's front sensor stands upright.
  int width = (int)CVPixelBufferGetWidth(picture), height = (int)CVPixelBufferGetHeight(picture);
  if (width != _width || height != _height) {
    // A recording can't change size.
    if (_encoder) return [self fail:@"The camera changed its picture size."];
    _width = width;
    _height = height;
    [self describe];
  }
  if (_recording) [self encode:picture at:when];
  // Showing it must never hold up recording it.
  if (atomic_exchange(&_previewing, YES)) return;
  CVPixelBufferRetain(picture);
  dispatch_async(_previewQueue, ^{
    [self show:picture];
    CVPixelBufferRelease(picture);
    self->_previewing = NO;
  });
}

static void putGeometry(uint8_t *to, int width, int height, int turn) {
  OSWriteBigInt16(to, 0, width);
  OSWriteBigInt16(to, 2, height);
  OSWriteBigInt16(to, 4, turn);
}

static uint8_t clamped(int v) { return v < 0 ? 0 : v > 255 ? 255 : v; }

/// On the preview queue: shrink a picture, and send it in full range.
- (void)show:(CVPixelBufferRef)picture {
  if (CVPixelBufferLockBaseAddress(picture, kCVPixelBufferLock_ReadOnly)) return;
  vImage_Buffer luma = {CVPixelBufferGetBaseAddressOfPlane(picture, 0),
                        CVPixelBufferGetHeightOfPlane(picture, 0),
                        CVPixelBufferGetWidthOfPlane(picture, 0),
                        CVPixelBufferGetBytesPerRowOfPlane(picture, 0)};
  vImage_Buffer chroma = {CVPixelBufferGetBaseAddressOfPlane(picture, 1),
                          CVPixelBufferGetHeightOfPlane(picture, 1),
                          CVPixelBufferGetWidthOfPlane(picture, 1),
                          CVPixelBufferGetBytesPerRowOfPlane(picture, 1)};
  // Both even, for the chroma.
  size_t longest = MAX(luma.width, luma.height);
  int w = (int)(luma.width * kSmallSize / longest) & ~1;
  int h = (int)(luma.height * kSmallSize / longest) & ~1;
  int count = w * h, quarter = count / 4;
  NSMutableData *message = [NSMutableData dataWithLength:6 + count * 3 / 2];
  NSMutableData *pairs = [NSMutableData dataWithLength:count / 2];
  uint8_t *out = message.mutableBytes, *uv = pairs.mutableBytes;
  putGeometry(out, w, h, _turn);
  out += 6;
  vImage_Buffer smallLuma = {out, h, w, w};
  vImage_Buffer smallChroma = {uv, h / 2, w / 2, w};
  vImage_Error failed = vImageScale_Planar8(&luma, &smallLuma, NULL, kvImageNoFlags) ||
                        vImageScale_CbCr8(&chroma, &smallChroma, NULL, kvImageNoFlags);
  CVPixelBufferUnlockBaseAddress(picture, kCVPixelBufferLock_ReadOnly);
  if (failed) return;
  for (int i = 0; i < count; i++) out[i] = clamped(((out[i] - 16) * 255 + 109) / 219);
  for (int i = 0; i < quarter; i++) {
    out[count + i] = clamped(128 + (uv[2 * i] - 128) * 255 / 224);
    out[count + quarter + i] = clamped(128 + (uv[2 * i + 1] - 128) * 255 / 224);
  }
  [self send:'Q' data:message];
}

// MARK: Recording

- (void)record {
  if (_closed || _recording) return;
  _described = NO;
  _wantKeyframe = YES;
  _recording = YES;
}

- (void)stopRecording {
  if (!_recording) return;
  _recording = NO;
  [self dropEncoder];
  [self send:'E' data:[NSData data]];
}

/// Send what it still holds, and let go of it.
- (void)dropEncoder {
  if (!_encoder) return;
  VTCompressionSessionCompleteFrames(_encoder, kCMTimeInvalid);
  VTCompressionSessionInvalidate(_encoder);
  CFRelease(_encoder);
  _encoder = NULL;
}

static void encoded(void *camera, void *frame, OSStatus status, VTEncodeInfoFlags flags,
                    CMSampleBufferRef sample) {
  if (status == noErr && sample && CMSampleBufferDataIsReady(sample)) {
    [(__bridge PhoneCamera *)camera encoded:sample];
  }
}

- (OSStatus)startEncoder {
  OSStatus status = VTCompressionSessionCreate(NULL, _width, _height, kCMVideoCodecType_H264, NULL,
                                               NULL, NULL, encoded, (__bridge void *)self,
                                               &_encoder);
  if (status) return status;
  NSDictionary *wanted = @{
    (id)kVTCompressionPropertyKey_RealTime : @YES,
    (id)kVTCompressionPropertyKey_ProfileLevel : (id)kVTProfileLevel_H264_High_AutoLevel,
    // 10 Mb/s at 1080p.
    (id)kVTCompressionPropertyKey_AverageBitRate : @(_width * _height * 5),
    (id)kVTCompressionPropertyKey_ExpectedFrameRate : @(kFPS),
    // Each keyframe starts a new piece of the file, which can then be uploaded.
    (id)kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration : @1,
    // The file writer relies on pictures arriving in the order they're shown.
    (id)kVTCompressionPropertyKey_AllowFrameReordering : @NO,
    (id)kVTCompressionPropertyKey_ColorPrimaries : (id)kCVImageBufferColorPrimaries_ITU_R_709_2,
    (id)kVTCompressionPropertyKey_TransferFunction :
        (id)kCVImageBufferTransferFunction_ITU_R_709_2,
    (id)kVTCompressionPropertyKey_YCbCrMatrix : (id)kCVImageBufferYCbCrMatrix_ITU_R_709_2,
  };
  [wanted enumerateKeysAndObjectsUsingBlock:^(id key, id value, BOOL *stop) {
    OSStatus refused = VTSessionSetProperty(self->_encoder, (__bridge CFStringRef)key,
                                            (__bridge CFTypeRef)value);
    if (refused) NSLog(@"encoder: %@ refused (%d)", key, (int)refused);
  }];
  return VTCompressionSessionPrepareToEncodeFrames(_encoder);
}

- (void)encode:(CVPixelBufferRef)picture at:(CMTime)when {
  // A second try, since iOS takes the encoder away in the background.
  OSStatus status = noErr;
  for (int attempt = 0; attempt < 2; attempt++) {
    if (!_encoder) {
      status = [self startEncoder];
      _wantKeyframe = YES;
    }
    if (!status) {
      NSDictionary *options =
          _wantKeyframe ? @{(id)kVTEncodeFrameOptionKey_ForceKeyFrame : @YES} : nil;
      status = VTCompressionSessionEncodeFrame(_encoder, picture, when, kCMTimeInvalid,
                                               (__bridge CFDictionaryRef)options, NULL, NULL);
    }
    if (!status) {
      _wantKeyframe = NO;
      return;
    }
    [self dropEncoder];
  }
  [self fail:[NSString stringWithFormat:@"The video encoder failed (%d).", (int)status]];
}

/// On the encoder's own thread, one at a time.
- (void)encoded:(CMSampleBufferRef)sample {
  static const uint8_t start[4] = {0, 0, 0, 1};
  CFArrayRef about = CMSampleBufferGetSampleAttachmentsArray(sample, false);
  BOOL key = YES;
  if (about && CFArrayGetCount(about)) {
    key = !CFDictionaryContainsKey(CFArrayGetValueAtIndex(about, 0),
                                   kCMSampleAttachmentKey_NotSync);
  }
  int lengthSize = 4;
  if (!_described) {
    if (!key) return;
    NSMutableData *sets = [NSMutableData dataWithLength:6];
    putGeometry(sets.mutableBytes, _width, _height, _turn);
    CMFormatDescriptionRef format = CMSampleBufferGetFormatDescription(sample);
    size_t count = 0;
    CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, 0, NULL, NULL, &count, &lengthSize);
    for (size_t i = 0; i < count; i++) {
      const uint8_t *set;
      size_t length;
      if (CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, i, &set, &length, NULL,
                                                             NULL)) {
        return;
      }
      [sets appendBytes:start length:4];
      [sets appendBytes:set length:length];
    }
    if (!count || lengthSize != 4) return;
    [self send:'C' data:sets];
    _described = YES;
  }

  CMBlockBufferRef block = CMSampleBufferGetDataBuffer(sample);
  size_t total = block ? CMBlockBufferGetDataLength(block) : 0;
  NSMutableData *message = [NSMutableData dataWithLength:9 + total];
  uint8_t *to = message.mutableBytes;
  CMTime when = CMTimeConvertScale(CMSampleBufferGetPresentationTimeStamp(sample), 1000000,
                                   kCMTimeRoundingMethod_Default);
  OSWriteBigInt64(to, 0, when.value);
  to[8] = key;
  to += 9;
  if (!total || CMBlockBufferCopyDataBytes(block, 0, total, to)) return;
  // Each piece is preceded by its length; Annex B wants a start code there.
  for (size_t at = 0; at + 4 <= total;) {
    uint32_t length = OSReadBigInt32(to, at);
    memcpy(to + at, start, 4);
    at += 4 + (size_t)length;
  }
  [self send:'N' data:message];
}

@end

// MARK: Sound

static void (*audioResumed)(void);
static BOOL audioInterrupted;

static void activateAudio(void) {
  AVAudioSession *audio = AVAudioSession.sharedInstance;
  NSError *error;
  // Not Bluetooth microphones: using one drops everything to telephone quality.
  if (![audio setCategory:AVAudioSessionCategoryPlayAndRecord
                     mode:AVAudioSessionModeDefault
                  options:AVAudioSessionCategoryOptionDefaultToSpeaker |
                          AVAudioSessionCategoryOptionAllowBluetoothA2DP
                    error:&error] ||
      ![audio setPreferredSampleRate:48000 error:&error] ||
      ![audio setPreferredIOBufferDuration:0.01 error:&error] ||
      ![audio setActive:YES error:&error]) {
    NSLog(@"audio session: %@", error);
  }
}

/// On the main thread, after a phone call or the like.
static void resumeAudio(void) {
  if (!audioInterrupted) return;
  audioInterrupted = NO;
  activateAudio();
  audioResumed();
}

// MARK: Called from Rust

// Only on the main thread. Permission requests should not race the first
// activation of the scene or the opening of the WKWebView.
static void (*permissionsAnswered)(void);
static BOOL permissionsRequested;

static void requestPermissionsIfActive(void) {
  if (!permissionsAnswered || permissionsRequested) return;
  BOOL active = UIApplication.sharedApplication.applicationState == UIApplicationStateActive;
  for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
    if (scene.activationState == UISceneActivationStateForegroundActive) active = YES;
  }
  if (!active) return;
  permissionsRequested = YES;
  [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                           completionHandler:^(BOOL microphone) {
                             activateAudio();
#if TARGET_OS_SIMULATOR
                             return permissionsAnswered();  // Its camera isn't a real one.
#endif
                             [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo
                                                      completionHandler:^(BOOL camera) {
                                                        permissionsAnswered();
                                                      }];
                           }];
}

/// Install lifecycle observers at app startup; `resumed` is called whenever
/// sound has to be started again.
void spacetime_phone_start(void (*resumed)(void)) {
  // Writing to a closed pipe is an ordinary error here, not a reason to die.
  signal(SIGPIPE, SIG_IGN);
  audioResumed = resumed;
  NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
  [center addObserverForName:AVAudioSessionInterruptionNotification
                      object:nil
                       queue:NSOperationQueue.mainQueue
                  usingBlock:^(NSNotification *note) {
                    NSNumber *type = note.userInfo[AVAudioSessionInterruptionTypeKey];
                    if (type.unsignedIntegerValue == AVAudioSessionInterruptionTypeBegan) {
                      audioInterrupted = YES;
                    } else {
                      resumeAudio();
                    }
                  }];
  // The end of an interruption isn't always announced.
  [center addObserverForName:UIApplicationDidBecomeActiveNotification
                      object:nil
                       queue:NSOperationQueue.mainQueue
                  usingBlock:^(NSNotification *note) {
                    resumeAudio();
                    requestPermissionsIfActive();
                  }];
  // Scene-based apps may become active without the old application delegate callback.
  [center addObserverForName:UISceneDidActivateNotification
                      object:nil
                       queue:NSOperationQueue.mainQueue
                  usingBlock:^(NSNotification *note) {
                    resumeAudio();
                    requestPermissionsIfActive();
                  }];
}

/// Request after the first UI state is rendered. Both device commands share
/// the same request; never prompt while the first scene is still inactive.
void spacetime_phone_request_permissions(void (*answered)(void)) {
  dispatch_async(dispatch_get_main_queue(), ^{
    permissionsAnswered = answered;
    requestPermissionsIfActive();
  });
}

/// One name per line; a camera's number is its line. The caller frees it.
char *spacetime_phone_cameras(void) {
  @autoreleasepool {
    return strdup([cameraNames() componentsJoinedByString:@"\n"].UTF8String);
  }
}

/// Takes ownership of both file descriptors. A negative index means the front camera.
void spacetime_phone_open_camera(int index, int output, int commands) {
  @autoreleasepool {
    [[[PhoneCamera alloc] initWithOutput:output commands:commands] startWithIndex:index];
  }
}

void spacetime_phone_copy(const char *text) {
  @autoreleasepool {
    NSString *copied = @(text);
    dispatch_async(dispatch_get_main_queue(), ^{
      UIPasteboard.generalPasteboard.string = copied;
    });
  }
}

/// Open a link in the browser.
void spacetime_phone_open(const char *url) {
  @autoreleasepool {
    NSURL *opened = [NSURL URLWithString:@(url)];
    if (!opened) return;
    dispatch_async(dispatch_get_main_queue(), ^{
      [UIApplication.sharedApplication openURL:opened options:@{} completionHandler:nil];
    });
  }
}

/// Leave a folder, and all that's in it, out of backups.
void spacetime_phone_keep_from_backup(const char *folder) {
  @autoreleasepool {
    NSURL *url = [NSURL fileURLWithPath:@(folder) isDirectory:YES];
    NSError *error = nil;
    if (![url setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:&error]) {
      NSLog(@"Keeping %@ from backups: %@", url.lastPathComponent, error);
    }
  }
}

/// The camera stops when the screen locks, so keep it on.
void spacetime_phone_in_session(bool yes) {
  dispatch_async(dispatch_get_main_queue(), ^{
    UIApplication.sharedApplication.idleTimerDisabled = yes;
  });
}
