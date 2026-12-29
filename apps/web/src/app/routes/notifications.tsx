import { createFileRoute } from '@tanstack/react-router'
import { RequireRole } from '@/features/auth/require-role'
import { NotificationsPage } from '@/features/notifications/notifications-page'

export const Route = createFileRoute('/notifications')({
  component: () => (
    <RequireRole roles={['admin']} title="通知">
      <NotificationsPage />
    </RequireRole>
  ),
})
