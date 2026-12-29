import { createFileRoute } from '@tanstack/react-router'
import { BroadcastConsole } from '@/features/studio/broadcast-console'

export const Route = createFileRoute('/studio/$roomId')({ component: Studio })

function Studio() {
  const { roomId } = Route.useParams()
  return <BroadcastConsole key={roomId} roomId={roomId} />
}
