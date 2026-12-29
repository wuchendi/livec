import type { ReactNode } from 'react'
import { Notice } from '@/shared/components/notice'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import type { Role } from './me'
import { useMe } from './me'

interface Props {
  roles: Role[]
  title: string
  children: ReactNode
}

/** Explains a page that the user may not open. The service checks every request itself. */
export function RequireRole({ roles, title, children }: Props) {
  if (roles.includes(useMe().role)) return children
  return (
    <>
      <PageHeader title={title} />
      <Notice
        title="没有权限"
        description="你的账号不能使用这个页面，需要的话请联系管理员。"
      />
    </>
  )
}
