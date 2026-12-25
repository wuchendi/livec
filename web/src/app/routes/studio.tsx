import { createFileRoute, Outlet } from '@tanstack/react-router'
import { RequireRole } from '@/features/auth/require-role'

export const Route = createFileRoute('/studio')({
  component: () => (
    <RequireRole roles={['streamer', 'admin']} title="主播台">
      <Outlet />
    </RequireRole>
  ),
})
