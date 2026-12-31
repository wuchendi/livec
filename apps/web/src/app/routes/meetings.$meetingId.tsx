import { createFileRoute } from '@tanstack/react-router'
import { MeetingPage } from '@/features/meeting/meeting-page'

export const Route = createFileRoute('/meetings/$meetingId')({
  component: Meeting,
})

function Meeting() {
  const { meetingId } = Route.useParams()
  return <MeetingPage key={meetingId} meetingId={meetingId} />
}
