import { useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'
import { useMeOrGuest } from '@/features/auth/me'
import { SignInLink } from '@/features/auth/sign-in-link'
import { Field } from '@/shared/components/field'
import { Notice } from '@/shared/components/notice'
import { Button } from '@/shared/components/ui/button'
import type { HttpError } from '@/shared/lib/http'
import { useEnterMutation } from './api'

interface Props {
  roomId: string
  refusal: HttpError
}

/** Stands in for a room that this person may not enter, or not yet. */
export function RefusedRoom({ roomId, refusal }: Props) {
  const isGuest = !useMeOrGuest()
  const client = useQueryClient()
  // Addresses of replays from before may no longer work after entering again
  useEffect(
    () => client.removeQueries({ queryKey: ['recordings', roomId] }),
    [client, roomId],
  )
  if (refusal.code === 'room_password') return <EntryForm roomId={roomId} />
  return (
    <Notice title="这是私密房间" description="只有受邀的用户可以进入">
      {isGuest && <SignInLink>登录后进入</SignInLink>}
    </Notice>
  )
}

function EntryForm({ roomId }: { roomId: string }) {
  const enter = useEnterMutation(roomId)
  return (
    <Notice title="这个房间需要密码" description="请向主播索取密码">
      <form
        className="w-full space-y-4 text-left"
        onSubmit={(event) => {
          event.preventDefault()
          const data = new FormData(event.currentTarget)
          enter.mutate(String(data.get('password')))
        }}
      >
        <Field
          id="entry-password"
          label="房间密码"
          name="password"
          type="password"
          autoComplete="off"
          maxLength={64}
          required
        />
        <Button type="submit" className="w-full" disabled={enter.isPending}>
          进入
        </Button>
      </form>
    </Notice>
  )
}
