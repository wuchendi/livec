import { createRootRoute, Link } from '@tanstack/react-router'
import { Shell } from '@/app/shell'
import { LoginGate } from '@/features/auth/login-gate'
import { Notice } from '@/shared/components/notice'
import { buttonVariants } from '@/shared/components/ui/button'
import { cn } from '@/shared/lib/utils'

export const Route = createRootRoute({
  component: () => (
    <LoginGate>
      <Shell />
    </LoginGate>
  ),
  notFoundComponent: () => (
    <Notice title="页面不存在" description="链接可能已经失效">
      <Link to="/" className={cn(buttonVariants({ variant: 'outline' }))}>
        返回房间列表
      </Link>
    </Notice>
  ),
})
