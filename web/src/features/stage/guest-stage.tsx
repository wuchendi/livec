import type { ReactNode } from 'react'
import { useEffect, useRef } from 'react'
import { toast } from 'sonner'
import { useMe } from '@/features/auth/me'
import { Button } from '@/shared/components/ui/button'
import { Input } from '@/shared/components/ui/input'
import type { Ticket } from './api'
import { useSeat } from './seat'
import { StageView } from './stage-view'
import { useStage } from './use-stage'

const GOODBYES = {
  rejected: '主播没有同意这次申请',
  removed: '主播已请你下台',
  left: '你已下台',
  ended: '直播已结束',
}

interface Props {
  roomId: string
  /** What the audience sees; hidden while the guest is on stage. */
  children: ReactNode
}

/** Lets a viewer ask for a place on stage and take it. */
export function GuestStage({ roomId, children }: Props) {
  const me = useMe()
  const { seat, state, request, leave, forget } = useSeat(roomId)
  const { room, join, leave: disconnect } = useStage()
  // Joins without another click only when the request was made on this page
  const isWaiting = useRef(false)
  const status = state?.status

  // biome-ignore lint/correctness/useExhaustiveDependencies: only a new status counts
  useEffect(() => {
    if (!state || state.status === 'requested') return
    if (state.status === 'accepted') {
      if (isWaiting.current) enter(state)
      isWaiting.current = false
      return
    }
    toast.info(GOODBYES[state.status])
    disconnect()
    forget()
  }, [status])

  function enter(ticket: Ticket) {
    join.mutate(async () => ticket)
  }

  function quit() {
    disconnect()
    leave.mutate()
  }

  if (room) {
    return (
      <StageView room={room}>
        <Button variant="outline" size="sm" onClick={quit}>
          下台
        </Button>
      </StageView>
    )
  }
  return (
    <>
      {children}
      <div className="mt-3 flex flex-wrap items-center gap-2 text-sm">
        {!seat && (
          <form
            className="flex gap-2"
            onSubmit={(event) => {
              event.preventDefault()
              const data = new FormData(event.currentTarget)
              isWaiting.current = true
              request.mutate(String(data.get('name')).trim())
            }}
          >
            <Input
              name="name"
              aria-label="你的昵称"
              placeholder="你的昵称"
              defaultValue={me.username}
              maxLength={100}
              pattern=".*\S.*"
              title="请输入昵称"
              required
            />
            <Button
              type="submit"
              variant="outline"
              disabled={request.isPending}
            >
              申请上台
            </Button>
          </form>
        )}
        {seat && status !== 'accepted' && (
          <>
            <span role="status">已申请，等待主播同意</span>
            <Button variant="outline" size="sm" onClick={quit}>
              取消申请
            </Button>
          </>
        )}
        {seat && state?.status === 'accepted' && (
          <>
            <span role="status">
              {join.isPending ? '正在上台…' : '主播已同意，你可以上台了'}
            </span>
            <Button
              size="sm"
              disabled={join.isPending}
              onClick={() => enter(state)}
            >
              上台
            </Button>
            <Button variant="outline" size="sm" onClick={quit}>
              放弃
            </Button>
          </>
        )}
      </div>
    </>
  )
}
