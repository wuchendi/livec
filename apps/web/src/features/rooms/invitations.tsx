import { UserPlusIcon, XIcon } from 'lucide-react'
import { useState } from 'react'
import { Field } from '@/shared/components/field'
import { LoadError } from '@/shared/components/load-error'
import { IconButton } from '@/shared/components/shell/layout/icon-button'
import { Button } from '@/shared/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/shared/components/ui/dialog'
import type { Room } from './api'
import { useInvitedQuery, useInviteMutation, useUninviteMutation } from './api'

/** A button that opens the invited users of a private room. */
export const InvitationsDialog = ({ room }: { room: Room }) => (
  <Dialog>
    <DialogTrigger
      render={<IconButton label={`邀请 ${room.name}`} icon={UserPlusIcon} />}
    />
    <DialogContent>
      <DialogHeader>
        <DialogTitle>可以进入“{room.name}”的用户</DialogTitle>
      </DialogHeader>
      <InviteForm roomId={room.id} />
      <InvitedUsers roomId={room.id} />
    </DialogContent>
  </Dialog>
)

function InviteForm({ roomId }: { roomId: string }) {
  const invite = useInviteMutation(roomId)
  const [username, setUsername] = useState('')
  return (
    <form
      className="flex items-end gap-2"
      onSubmit={(event) => {
        event.preventDefault()
        invite.mutate(username, { onSuccess: () => setUsername('') })
      }}
    >
      <div className="flex-1">
        <Field
          id="invited-username"
          label="用户名"
          value={username}
          onChange={(event) => setUsername(event.target.value)}
          autoComplete="off"
          maxLength={32}
          required
        />
      </div>
      <Button type="submit" disabled={invite.isPending}>
        邀请
      </Button>
    </form>
  )
}

function InvitedUsers({ roomId }: { roomId: string }) {
  const { data: invited, error, refetch } = useInvitedQuery(roomId)
  const uninvite = useUninviteMutation(roomId)
  if (!invited) {
    return (
      error && (
        <LoadError title="名单加载失败" error={error} onRetry={refetch} />
      )
    )
  }
  if (invited.length === 0)
    return <p className="text-muted-foreground">还没有邀请任何人</p>
  return (
    <ul aria-label="已邀请" className="max-h-60 divide-y overflow-y-auto">
      {invited.map(({ id, username }) => (
        <li key={id} className="flex items-center justify-between py-1">
          <span className="min-w-0 truncate">{username}</span>
          <IconButton
            label={`取消邀请 ${username}`}
            icon={XIcon}
            disabled={uninvite.isPending}
            onClick={() => uninvite.mutate(id)}
          />
        </li>
      ))}
    </ul>
  )
}
