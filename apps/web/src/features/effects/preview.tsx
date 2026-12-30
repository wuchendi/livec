import { useEffect, useRef } from 'react'
import type { PictureState } from './picture'
import { STATE_TEXTS } from './start-effects'

interface Props {
  label: string
  track: MediaStreamTrack
  /** Of the effects. */
  state?: PictureState
}

/** Shows a picture without sound, and what happened to its effects. */
export function Preview({ label, track, state }: Props) {
  const element = useRef<HTMLVideoElement>(null)
  useEffect(() => {
    element.current!.srcObject = new MediaStream([track])
  }, [track])
  const text = state && STATE_TEXTS[state]
  return (
    <>
      <video
        ref={element}
        className="aspect-video w-full rounded-xl bg-stage"
        autoPlay
        muted
        playsInline
        aria-label={label}
      />
      {text && (
        <p role="status" className="text-sm text-destructive">
          {text}
        </p>
      )}
    </>
  )
}
