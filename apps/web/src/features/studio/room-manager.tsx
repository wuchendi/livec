import { PlusIcon } from 'lucide-react'
import { useCreateRoomMutation } from '@/features/rooms/api'
import { RoomActions } from '@/features/rooms/room-actions'
import { RoomDialog } from '@/features/rooms/room-dialog'
import { RoomTable } from '@/features/rooms/room-table'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import { useShellNavigate } from '@/shared/components/shell/router'
import { Button } from '@/shared/components/ui/button'

export function RoomManager() {
  const navigate = useShellNavigate()
  const create = useCreateRoomMutation()
  return (
    <>
      <PageHeader
        title="我的房间"
        actions={
          <RoomDialog
            trigger={
              <Button size="sm">
                <PlusIcon />
                新建房间
              </Button>
            }
            onSubmit={async (values) => {
              const { id } = await create.mutateAsync(values)
              navigate(`/studio/${id}`)
            }}
          />
        }
      />
      <RoomTable
        scope="own"
        base="/studio"
        actions={(room) => <RoomActions room={room} />}
        empty="新建一个房间，就可以开始直播"
      />
    </>
  )
}
