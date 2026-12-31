import { Link } from '@tanstack/react-router'
import { ScissorsIcon } from 'lucide-react'
import { formatDuration } from '@/shared/lib/format'
import type { Clip } from './api'

/** Name and length of a clip, or why it does not play yet. */
export function ClipLink({ roomId, clip }: { roomId: string; clip: Clip }) {
  const content = (
    <>
      <ScissorsIcon className="size-4 shrink-0 text-muted-foreground" />
      <span className="truncate">{clip.name}</span>
      <span className="ml-auto shrink-0 text-muted-foreground tabular-nums">
        {clip.duration_ms !== null
          ? formatDuration(clip.duration_ms)
          : clip.state === 'failed'
            ? '生成失败'
            : '正在生成…'}
      </span>
    </>
  )
  const className = 'flex min-w-0 flex-1 items-center gap-2 px-4 py-3'
  if (clip.duration_ms === null) {
    return <p className={`${className} text-muted-foreground`}>{content}</p>
  }
  return (
    <Link
      to="/rooms/$roomId/clips/$clipId"
      params={{ roomId, clipId: clip.id }}
      className={`${className} outline-none hover:bg-muted/50 focus-visible:ring-2 focus-visible:ring-ring`}
    >
      {content}
    </Link>
  )
}
