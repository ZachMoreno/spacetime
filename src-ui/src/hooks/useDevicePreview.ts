import { useCallback, useEffect, useRef, useState } from 'react'

export interface DeviceInfo {
  deviceId: string
  label: string
}

export interface DevicePreview {
  cameras: DeviceInfo[]
  microphones: DeviceInfo[]
  speakers: DeviceInfo[]
  selectedCamera: string
  selectedMic: string
  selectedSpeaker: string
  setSelectedCamera: (id: string) => void
  setSelectedMic: (id: string) => void
  setSelectedSpeaker: (id: string) => void
  videoRef: React.RefObject<HTMLVideoElement | null>
  audioLevel: number
  permissionError: string | null
}

function toDeviceInfo(d: MediaDeviceInfo, index: number): DeviceInfo {
  return { deviceId: d.deviceId, label: d.label || `Device ${index + 1}` }
}

export function useDevicePreview(): DevicePreview {
  const [cameras, setCameras] = useState<DeviceInfo[]>([])
  const [microphones, setMicrophones] = useState<DeviceInfo[]>([])
  const [speakers, setSpeakers] = useState<DeviceInfo[]>([])
  const [selectedCamera, setSelectedCamera] = useState('')
  const [selectedMic, setSelectedMic] = useState('')
  const [selectedSpeaker, setSelectedSpeaker] = useState('')
  const [audioLevel, setAudioLevel] = useState(0)
  const [permissionError, setPermissionError] = useState<string | null>(null)

  const videoRef = useRef<HTMLVideoElement | null>(null)
  const streamRef = useRef<MediaStream | null>(null)
  const audioCtxRef = useRef<AudioContext | null>(null)
  const animFrameRef = useRef<number>(0)
  const initializedRef = useRef(false)

  const enumerateDevices = useCallback(async () => {
    const all = await navigator.mediaDevices.enumerateDevices()
    const cams = all.filter((d) => d.kind === 'videoinput').map(toDeviceInfo)
    const mics = all.filter((d) => d.kind === 'audioinput').map(toDeviceInfo)
    const spks = all.filter((d) => d.kind === 'audiooutput').map(toDeviceInfo)
    setCameras(cams)
    setMicrophones(mics)
    setSpeakers(spks)
    if (!initializedRef.current) {
      initializedRef.current = true
      if (cams[0]) setSelectedCamera(cams[0].deviceId)
      if (mics[0]) setSelectedMic(mics[0].deviceId)
      if (spks[0]) setSelectedSpeaker(spks[0].deviceId)
    }
  }, [])

  // request permissions independently so a missing camera/mic doesn't block the other
  useEffect(() => {
    async function requestPermissions() {
      const results = await Promise.allSettled([
        navigator.mediaDevices.getUserMedia({ video: true }),
        navigator.mediaDevices.getUserMedia({ audio: true }),
      ])

      results.forEach((r) => {
        if (r.status === 'fulfilled') r.value.getTracks().forEach((t) => t.stop())
      })

      const allFailed = results.every((r) => r.status === 'rejected')
      if (allFailed) {
        const err = (results[0] as PromiseRejectedResult).reason
        setPermissionError(err?.message ?? 'Permission denied')
        return
      }

      await enumerateDevices()
    }

    requestPermissions()
    navigator.mediaDevices.addEventListener('devicechange', enumerateDevices)
    return () => navigator.mediaDevices.removeEventListener('devicechange', enumerateDevices)
  }, [enumerateDevices])

  // start/restart preview stream when selected devices change
  useEffect(() => {
    if (!selectedMic) return

    let cancelled = false

    function stopCurrent() {
      cancelAnimationFrame(animFrameRef.current)
      streamRef.current?.getTracks().forEach((t) => t.stop())
      audioCtxRef.current?.close()
      streamRef.current = null
      audioCtxRef.current = null
    }

    stopCurrent()

    const videoConstraint = selectedCamera
      ? { deviceId: { ideal: selectedCamera } }
      : false

    const audioConstraint = selectedMic
      ? { deviceId: { ideal: selectedMic } }
      : true

    navigator.mediaDevices
      .getUserMedia({ video: videoConstraint || false, audio: audioConstraint })
      .then((stream) => {
        if (cancelled) {
          stream.getTracks().forEach((t) => t.stop())
          return
        }

        streamRef.current = stream

        if (videoRef.current) {
          videoRef.current.srcObject = stream
        }

        const audioCtx = new AudioContext()
        audioCtxRef.current = audioCtx
        const source = audioCtx.createMediaStreamSource(stream)
        const analyser = audioCtx.createAnalyser()
        analyser.fftSize = 256
        source.connect(analyser)

        const data = new Uint8Array(analyser.frequencyBinCount)
        function tick() {
          analyser.getByteFrequencyData(data)
          const avg = data.reduce((a, b) => a + b, 0) / data.length
          setAudioLevel(avg / 255)
          animFrameRef.current = requestAnimationFrame(tick)
        }
        tick()
      })
      .catch((err) => setPermissionError(err.message))

    return () => {
      cancelled = true
      stopCurrent()
      setAudioLevel(0)
    }
  }, [selectedCamera, selectedMic])

  return {
    cameras, microphones, speakers,
    selectedCamera, selectedMic, selectedSpeaker,
    setSelectedCamera, setSelectedMic, setSelectedSpeaker,
    videoRef, audioLevel, permissionError,
  }
}
