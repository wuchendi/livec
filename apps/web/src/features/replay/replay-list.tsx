import { Link } from '@tanstack/react-router'
import { PlayIcon } from 'lucide-react'
import { formatDate, formatDuration } from '@/shared/lib/format'
import { useRecordingsQuery } from './api'
import { ClipLink } from './clip-link'

/** Replays of a room with their clips, latest first; nothing when there are none. */
export function ReplayList({ roomId }: { roomId: string }) {
  const { data: recordings = [] } = useRecordingsQuery(roomId)
  if (recordings.length === 0) return null
  return (
    <section className="mt-6">
      <h2 className="mb-2 text-sm font-medium">回放</h2>
      <ul className="divide-y rounded-lg border text-sm">
        {recordings.map((recording) => (
          <li key={recording.id}>
            {recording.duration_ms === null ? (
              <p className="flex justify-between px-4 py-3 text-muted-foreground">
                {formatDate(recording.started_ms)}
                <span>正在生成…</span>
              </p>
            ) : (
              <Link
                to="/rooms/$roomId/replays/$recordingId"
                params={{ roomId, recordingId: recording.id }}
                className="flex items-center gap-2 px-4 py-3 outline-none hover:bg-muted/50 focus-visible:ring-2 focus-visible:ring-ring"
              >
                <PlayIcon className="size-4 text-muted-foreground" />
                {formatDate(recording.started_ms)}
                <span className="ml-auto text-muted-foreground tabular-nums">
                  {formatDuration(recording.duration_ms)}
                </span>
              </Link>
            )}
            {recording.clips.length > 0 && (
              <ul aria-label="片段" className="pl-6">
                {recording.clips.map((clip) => (
                  <li key={clip.id} className="flex">
                    <ClipLink roomId={roomId} clip={clip} />
                  </li>
                ))}
              </ul>
            )}
          </li>
        ))}
      </ul>
    </section>
  )
}
