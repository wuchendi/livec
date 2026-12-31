import { Outlet } from '@tanstack/react-router'
import {
  BellIcon,
  HandshakeIcon,
  LayoutListIcon,
  PlayIcon,
  RadioIcon,
  ScrollTextIcon,
  ShieldAlertIcon,
  UsersIcon,
  VideoIcon,
} from 'lucide-react'
import type { Role } from '@/features/auth/me'
import { useMe } from '@/features/auth/me'
import { UserMenu } from '@/features/auth/user-menu'
import { BrowserNotices } from '@/features/notifications/browser-notices'
import { RoomsPanel } from '@/features/rooms/rooms-panel'
import { ModeToggle } from '@/shared/components/mode-toggle'
import { shellLabelsZh } from '@/shared/components/shell/core/labels'
import type { ShellSpace } from '@/shared/components/shell/core/spaces'
import { AppShell } from '@/shared/components/shell/layout/app-shell'

const STUDIO = {
  key: 'studio',
  href: '/studio',
  label: '主播台',
  icon: VideoIcon,
}
const WATCH = {
  key: 'watch',
  href: '/',
  label: '直播',
  icon: RadioIcon,
  match: ['/rooms'],
}

const MEETINGS = {
  key: 'meetings',
  href: '/meetings',
  label: '会议',
  icon: HandshakeIcon,
}

const SPACES: Record<Role, ShellSpace[]> = {
  guest: [],
  viewer: [WATCH],
  streamer: [WATCH, STUDIO, MEETINGS],
  admin: [
    WATCH,
    STUDIO,
    MEETINGS,
    { key: 'manage', href: '/manage', label: '房间管理', icon: LayoutListIcon },
    { key: 'users', href: '/users', label: '用户', icon: UsersIcon },
    {
      key: 'moderation',
      href: '/moderation',
      label: '内容审核',
      icon: ShieldAlertIcon,
    },
    { key: 'audit', href: '/audit', label: '操作记录', icon: ScrollTextIcon },
    {
      key: 'notifications',
      href: '/notifications',
      label: '通知',
      icon: BellIcon,
    },
  ],
}

const PANELS = {
  watch: () => <RoomsPanel title="直播间" scope="watch" base="/rooms" />,
  studio: () => <RoomsPanel title="我的房间" scope="own" base="/studio" />,
}

export function Shell() {
  const { role, cohost } = useMe()
  return (
    <AppShell
      spaces={SPACES[role].filter((space) => cohost || space !== MEETINGS)}
      panels={PANELS}
      homeHref="/"
      logo={<PlayIcon className="size-4 fill-current" />}
      logoLabel="livec"
      account={
        <div className="flex flex-col items-center gap-1">
          <ModeToggle />
          <UserMenu />
        </div>
      }
      labels={shellLabelsZh}
    >
      <Outlet />
      {role !== 'viewer' && <BrowserNotices />}
    </AppShell>
  )
}
