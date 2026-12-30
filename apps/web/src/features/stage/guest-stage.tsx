import type { ReactNode } from 'react'
import { useEffect, useRef } from 'react'
import { Consent } from '@/features/effects/consent'
import { EffectsDialog } from '@/features/effects/effects-dialog'
import { Button } from '@/shared/components/ui/button'
import type { Ticket } from './api'
import { useSeat } from './seat'
import { StageView } from './stage-view'
import { useStage } from './use-stage'

const GOODBYES = {
  rejected: '主播没有同意这次申请',
  removed: '主播已请你下台',
}

interface Props {
  roomId: string
  /** What the audience sees; hidden while the guest is on stage. */
  children: ReactNode
}

/** Lets a viewer ask for a place on stage and take it. */
export function GuestStage({ roomId, children }: Props) {
  const { seat, request, leave } = useSeat(roomId)
  const { room, devices, join, leave: disconnect } = useStage()
  // Joins without another click only when the request was made on this page
  const isWaiting = useRef(false)
  const status = seat?.status

  // biome-ignore lint/correctness/useExhaustiveDependencies: only a new status counts
  useEffect(() => {
    if (!seat || seat.status === 'requested') return
    if (seat.status !== 'accepted') disconnect()
    else if (isWaiting.current) enter(seat)
    isWaiting.current = false
  }, [status])

  function enter(ticket: Ticket) {
    join.mutate(async () => ticket)
  }

  function quit() {
    disconnect()
    leave.mutate()
  }

  if (room && devices) {
    return (
      <StageView room={room} devices={devices}>
        <Button variant="outline" size="sm" onClick={quit}>
          下台
        </Button>
      </StageView>
    )
  }

  function controls() {
    if (!seat) return null
    switch (seat.status) {
      case 'requested':
        return (
          <>
            <span role="status">已申请，等待主播同意</span>
            <Button variant="outline" size="sm" onClick={quit}>
              取消申请
            </Button>
          </>
        )
      case 'accepted':
        return (
          <>
            <span role="status">
              {join.isPending ? '正在上台…' : '主播已同意，你可以上台了'}
            </span>
            <Button
              size="sm"
              disabled={join.isPending}
              onClick={() => enter(seat)}
            >
              上台
            </Button>
            <Button variant="outline" size="sm" onClick={quit}>
              放弃
            </Button>
          </>
        )
      default:
        return (
          <>
            {(seat.status === 'rejected' || seat.status === 'removed') && (
              <span role="status">{GOODBYES[seat.status]}</span>
            )}
            <Button
              variant="outline"
              size="sm"
              disabled={request.isPending}
              onClick={() => {
                isWaiting.current = true
                request.mutate()
              }}
            >
              申请上台
            </Button>
          </>
        )
    }
  }

  const proceed = devices?.camera.proceed
  return (
    <>
      {children}
      {proceed && (
        <div className="mt-3">
          <Consent onProceed={proceed} />
        </div>
      )}
      <div className="mt-3 flex flex-wrap items-center gap-2 text-sm">
        {controls()}
        {/* The key closes it when the guest is accepted, because it may hold the camera and hide a question */}
        <EffectsDialog
          key={String(join.isPending)}
          isDisabled={join.isPending}
        />
      </div>
    </>
  )
}
