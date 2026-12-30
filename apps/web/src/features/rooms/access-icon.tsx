import { EyeOffIcon, LockIcon } from 'lucide-react'
import type { Room } from './api'

/** Marks rooms that not everybody may enter. */
export function AccessIcon({ access }: Pick<Room, 'access'>) {
  if (access === 'open') return null
  const [Icon, label] =
    access === 'password' ? [LockIcon, '需要密码'] : [EyeOffIcon, '私密房间']
  return (
    <Icon
      role="img"
      aria-label={label}
      className="size-3.5 shrink-0 text-muted-foreground"
    />
  )
}
