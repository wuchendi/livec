import { useEffect, useRef } from 'react'

interface Props {
  label: string
  track: MediaStreamTrack
  /** What happened to its effects. */
  notice?: string
}

/** Shows a picture without sound. */
export function Preview({ label, track, notice }: Props) {
  const element = useRef<HTMLVideoElement>(null)
  useEffect(() => {
    element.current!.srcObject = new MediaStream([track])
  }, [track])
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
      {notice && (
        <p role="status" className="text-sm text-destructive">
          {notice}
        </p>
      )}
    </>
  )
}
