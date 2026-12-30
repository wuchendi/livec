import { createFileRoute } from '@tanstack/react-router'
import { RequireRole } from '@/features/auth/require-role'
import { ModerationPage } from '@/features/moderation/moderation-page'

export const Route = createFileRoute('/moderation')({
  component: () => (
    <RequireRole roles={['admin']} title="内容审核">
      <ModerationPage />
    </RequireRole>
  ),
})
