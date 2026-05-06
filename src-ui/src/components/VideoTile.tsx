import { useEffect, useRef } from 'react'
import { Participant, Track } from 'livekit-client'

interface VideoTileProps {
  participant: Participant
  label?: string
}

export function VideoTile({ participant, label }: VideoTileProps) {
  const videoRef = useRef<HTMLVideoElement>(null)
  const audioRef = useRef<HTMLAudioElement>(null)

  useEffect(() => {
    const videoPublication = participant.getTrackPublication(Track.Source.Camera)
    const audioPublication = participant.getTrackPublication(Track.Source.Microphone)

    if (videoPublication?.track && videoRef.current) {
      videoPublication.track.attach(videoRef.current)
    }
    if (audioPublication?.track && audioRef.current) {
      audioPublication.track.attach(audioRef.current)
    }

    return () => {
      videoPublication?.track?.detach()
      audioPublication?.track?.detach()
    }
  }, [participant])

  return (
    <div
      className="relative rounded-lg overflow-hidden"
      style={{ background: 'var(--code-bg)', border: '1px solid var(--border)' }}
    >
      <video
        ref={videoRef}
        autoPlay
        playsInline
        muted
        className="w-full h-full object-cover aspect-video"
      />
      <audio ref={audioRef} autoPlay />
      {label && (
        <span
          className="absolute bottom-2 left-2 text-xs px-2 py-0.5 rounded"
          style={{ background: 'rgba(0,0,0,0.5)', color: '#fff' }}
        >
          {label}
        </span>
      )}
    </div>
  )
}
