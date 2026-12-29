import { createFileRoute } from '@tanstack/react-router'
import { AuditPage } from '@/features/audit/audit-page'
import { RequireRole } from '@/features/auth/require-role'

export const Route = createFileRoute('/audit')({
  component: () => (
    <RequireRole roles={['admin']} title="操作记录">
      <AuditPage />
    </RequireRole>
  ),
})
