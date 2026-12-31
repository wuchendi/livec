import { createFileRoute } from '@tanstack/react-router'
import { RequireRole } from '@/features/auth/require-role'
import { MeetingManager } from '@/features/meeting/meeting-manager'

export const Route = createFileRoute('/meetings/')({
  component: () => (
    <RequireRole roles={['streamer', 'admin']} title="会议">
      <MeetingManager />
    </RequireRole>
  ),
})
