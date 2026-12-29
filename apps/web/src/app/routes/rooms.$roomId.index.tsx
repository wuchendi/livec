import { createFileRoute } from '@tanstack/react-router'
import { WatchRoom } from '@/features/watch/watch-room'

export const Route = createFileRoute('/rooms/$roomId/')({ component: Watch })

function Watch() {
  return <WatchRoom roomId={Route.useParams().roomId} />
}
