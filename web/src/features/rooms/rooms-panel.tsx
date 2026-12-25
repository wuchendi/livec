import { isActivePath } from '@/shell/core/spaces'
import type { ShellDotTone } from '@/shell/layout/panel'
import { PanelFrame, PanelRow, PanelSection } from '@/shell/layout/panel'
import { useShellPathname } from '@/shell/router'
import type { Status } from './api'
import { isActive, useRoomsQuery } from './api'

const TONES: Record<Status, ShellDotTone> = {
  ready: 'info',
  live: 'danger',
  interrupted: 'warning',
  ended: 'muted',
}

interface Props {
  title: string
  /** Path of the area that opens a room, such as `/studio`. */
  base: string
  /** Shows only the rooms that the user manages. */
  isManaging?: boolean
}

/** Rooms beside the page, those with a broadcast first. */
export function RoomsPanel({ title, base, isManaging }: Props) {
  const { data = [] } = useRoomsQuery()
  const rooms = isManaging ? data.filter((room) => room.can_manage) : data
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
