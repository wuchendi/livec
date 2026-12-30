import { isActivePath } from '@/shared/components/shell/core/spaces'
import type { ShellDotTone } from '@/shared/components/shell/layout/panel'
import {
  PanelFrame,
  PanelRow,
  PanelSection,
} from '@/shared/components/shell/layout/panel'
import { useShellPathname } from '@/shared/components/shell/router'
import { AccessIcon } from './access-icon'
import type { Scope, Status } from './api'
import { isActive, useRoomsQuery } from './api'

const TONES: Record<Status, ShellDotTone> = {
  ready: 'info',
  live: 'danger',
  interrupted: 'warning',
  ended: 'muted',
}

interface Props {
  title: string
  scope: Scope
  /** Path of the area that opens a room, such as `/studio`. */
  base: string
}

/** Rooms beside the page, those with a broadcast first. */
export function RoomsPanel({ title, scope, base }: Props) {
  const { data: rooms = [] } = useRoomsQuery(scope)
  const pathname = useShellPathname()
  const groups = [
    { label: '进行中', rooms: rooms.filter(isActive) },
    { label: '未开播', rooms: rooms.filter((room) => !isActive(room)) },
  ]
  return (
    <PanelFrame title={title}>
      {groups.map(
        (group) =>
          group.rooms.length > 0 && (
            <PanelSection key={group.label} label={group.label}>
              {group.rooms.map((room) => (
                <PanelRow
                  key={room.id}
                  href={`${base}/${room.id}`}
                  dot={TONES[room.status ?? 'ended']}
                  active={isActivePath(pathname, {
                    href: `${base}/${room.id}`,
                  })}
                  title={room.name}
                  count={
                    room.access === 'open' ? null : (
                      <AccessIcon access={room.access} />
                    )
                  }
                >
                  {room.name}
                </PanelRow>
              ))}
            </PanelSection>
          ),
      )}
    </PanelFrame>
  )
}
