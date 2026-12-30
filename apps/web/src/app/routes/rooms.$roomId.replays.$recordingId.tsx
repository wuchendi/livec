import { createFileRoute } from '@tanstack/react-router'
import { WatchReplay } from '@/features/replay/watch-replay'

export const Route = createFileRoute('/rooms/$roomId/replays/$recordingId')({
  component: Replay,
})

function Replay() {
  const { roomId, recordingId } = Route.useParams()
  return (
    <WatchReplay
      key={recordingId}
      roomId={roomId}
      media={{ kind: 'recordings', id: recordingId }}
    />
  )
}
