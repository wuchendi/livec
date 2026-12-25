import { createFileRoute } from '@tanstack/react-router'
import { RequireRole } from '@/features/auth/require-role'
import { UsersPage } from '@/features/users/users-page'

export const Route = createFileRoute('/users')({
  component: () => (
    <RequireRole roles={['admin']} title="用户">
      <UsersPage />
    </RequireRole>
  ),
})
