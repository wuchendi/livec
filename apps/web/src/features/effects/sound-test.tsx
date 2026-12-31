import { MicIcon } from 'lucide-react'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import { Button } from '@/shared/components/ui/button'

const LENGTH_MS = 5000

interface Props {
  track: MediaStreamTrack
  /** Id of the loudspeaker; the usual one when missing. */
  speaker?: string | undefined
}

/** Records what others would hear and plays it. */
export function SoundTest({ track, speaker }: Props) {
  const [isRecording, setIsRecording] = useState(false)
  const [url, setUrl] = useState('')

  useEffect(() => () => URL.revokeObjectURL(url), [url])

  // Starts again when the sound changes, because a former track may end
  useEffect(() => {
    if (!isRecording) return
    let recorder: MediaRecorder
    try {
      recorder = new MediaRecorder(new MediaStream([track]))
      recorder.start()
    } catch {
      toast.error('录不到声音，请检查麦克风')
      return setIsRecording(false)
    }
    recorder.ondataavailable = ({ data }) => {
      setUrl(URL.createObjectURL(data))
      setIsRecording(false)
    }
    const stop = () => {
      if (recorder.state !== 'inactive') recorder.stop()
    }
    const timer = setTimeout(stop, LENGTH_MS)
    return () => {
      clearTimeout(timer)
      recorder.ondataavailable = null
      stop()
    }
  }, [isRecording, track])

  return (
    <div className="space-y-2">
      <Button
        variant="outline"
        disabled={isRecording}
        onClick={() => {
          setUrl('')
          setIsRecording(true)
        }}
      >
        <MicIcon />
        {isRecording ? '正在录音，请说话…' : '试音 5 秒'}
      </Button>
      {url && (
        <audio
          ref={(element) => {
            if (speaker) void element?.setSinkId(speaker).catch(() => {})
          }}
          className="w-full"
          src={url}
          autoPlay
          controls
          aria-label="试音录音"
        />
      )}
    </div>
  )
}
