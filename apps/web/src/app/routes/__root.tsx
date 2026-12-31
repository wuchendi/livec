import { createRootRoute, Link, Outlet, useMatch } from '@tanstack/react-router'
import { Shell } from '@/app/shell'
import { LoginGate } from '@/features/auth/login-gate'
import { Notice } from '@/shared/components/notice'
import { FILL_PAGE } from '@/shared/components/shell/layout/app-shell'
import {
  PAGE_GUTTER,
  PAGE_TOP,
} from '@/shared/components/shell/layout/page-context'
import { buttonVariants } from '@/shared/components/ui/button'
import { cn } from '@/shared/lib/utils'

export const Route = createRootRoute({
  component: Root,
  notFoundComponent: () => (
    <Notice title="页面不存在" description="链接可能已经失效">
      <Link to="/" className={cn(buttonVariants({ variant: 'outline' }))}>
        返回房间列表
      </Link>
    </Notice>
  ),
})

/** Guests see the sign-in, or one room or meeting and nothing else of the site. */
function Root() {
  const room = useMatch({ from: '/rooms/$roomId/', shouldThrow: false })
  const meeting = useMatch({
    from: '/meetings/$meetingId',
    shouldThrow: false,
  })
  const login = useMatch({ from: '/login', shouldThrow: false })
  const guestPage = room ? (
    <main className={cn(PAGE_GUTTER, PAGE_TOP, 'pb-6')}>
      <Outlet />
    </main>
  ) : meeting ? (
    <main className="h-dvh overflow-y-auto">
      <div className={cn(PAGE_GUTTER, PAGE_TOP, FILL_PAGE, 'pb-6')}>
        <Outlet />
      </div>
    </main>
  ) : (
    login && <Outlet />
  )
  return (
    <LoginGate guestPage={guestPage}>
      {login ? <Outlet /> : <Shell />}
    </LoginGate>
  )
}
