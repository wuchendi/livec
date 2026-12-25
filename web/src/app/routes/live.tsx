import { createFileRoute } from '@tanstack/react-router'
import { RequireRole } from '@/features/auth/require-role'
import { LivePage } from '@/features/live/live-page'

export const Route = createFileRoute('/live')({
  component: () => (
    <RequireRole roles={['admin']} title="直播管理">
      <LivePage />
    </RequireRole>
  ),
})
