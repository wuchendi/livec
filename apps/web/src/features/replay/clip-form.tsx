import type { RefObject } from 'react'
import { useState } from 'react'
import { Button } from '@/shared/components/ui/button'
import { Input } from '@/shared/components/ui/input'
import { Label } from '@/shared/components/ui/label'
import { formatDuration, parseDuration } from '@/shared/lib/format'
import { useCreateClipMutation } from './api'
import { ClipName } from './clip-actions'

interface Props {
  roomId: string
  recordingId: string
  durationMs: number
  /** The player of the replay. */
  video: RefObject<HTMLVideoElement | null>
}

/** Cuts a clip from the replay that plays above. */
export function ClipForm({ roomId, recordingId, durationMs, video }: Props) {
  const create = useCreateClipMutation(roomId, recordingId)
  const [start, setStart] = useState('')
  const [end, setEnd] = useState('')
  const position = () => formatDuration(video.current!.currentTime * 1000)

  function cut(form: HTMLFormElement) {
    const end_ms = parseDuration(end)
    create.mutate(
      {
        name: String(new FormData(form).get('name')).trim(),
        start_ms: parseDuration(start),
        // The end of the replay is shown in whole seconds, which can be later than it is
        end_ms:
          end_ms - durationMs < 1000 ? Math.min(end_ms, durationMs) : end_ms,
      },
      {
        onSuccess: () => {
          form.reset()
          setStart('')
          setEnd('')
        },
      },
    )
  }

  return (
    <section className="mt-6">
      <h2 className="mb-2 text-sm font-medium">剪辑片段</h2>
      <form
        className="grid gap-4 rounded-lg border p-4 sm:grid-cols-2"
        onSubmit={(event) => {
          event.preventDefault()
          cut(event.currentTarget)
        }}
      >
        <TimeField
          id="clip-start"
          label="开始"
          value={start}
          onChange={setStart}
          onTake={() => setStart(position())}
        />
        <TimeField
          id="clip-end"
          label="结束"
          value={end}
          onChange={setEnd}
          onTake={() => setEnd(position())}
        />
        <div className="sm:col-span-2">
          <ClipName id="clip-name" />
        </div>
        <div className="flex flex-wrap items-center justify-between gap-2 sm:col-span-2">
          <p className="text-sm text-muted-foreground">
            剪辑的开始和结束可能相差约 2 秒。
          </p>
          <Button type="submit" size="sm" disabled={create.isPending}>
            剪辑
          </Button>
        </div>
      </form>
    </section>
  )
}

interface TimeFieldProps {
  id: string
  label: string
  value: string
  onChange: (value: string) => void
  onTake: () => void
}

const TimeField = ({ id, label, value, onChange, onTake }: TimeFieldProps) => (
  <div className="space-y-2">
    <Label htmlFor={id}>{label}</Label>
    <div className="flex gap-2">
      <Input
        id={id}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        placeholder="0:00"
        pattern="\d+[:：][0-5]\d([:：][0-5]\d)?"
        title="时间的格式是 1:05 或 1:02:05"
        autoComplete="off"
        required
      />
      <Button
        variant="outline"
        aria-label={`用当前位置作为${label}`}
        onClick={onTake}
      >
        取当前位置
      </Button>
    </div>
  </div>
)
