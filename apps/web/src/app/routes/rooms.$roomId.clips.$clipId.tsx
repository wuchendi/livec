import { createFileRoute } from '@tanstack/react-router'
import { WatchReplay } from '@/features/replay/watch-replay'

export const Route = createFileRoute('/rooms/$roomId/clips/$clipId')({
  component: Clip,
})

function Clip() {
  const { roomId, clipId } = Route.useParams()
  return (
    <WatchReplay
      key={clipId}
      roomId={roomId}
      media={{ kind: 'clips', id: clipId }}
    />
  )
}
