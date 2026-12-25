import { PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react'
import type { Room } from '@/features/rooms/api'
import {
  isActive,
  useCreateRoomMutation,
  useDeleteRoomMutation,
  useUpdateRoomMutation,
} from '@/features/rooms/api'
import { RoomTable } from '@/features/rooms/room-table'
import { ConfirmDialog } from '@/shared/components/confirm-dialog'
import { Button } from '@/shared/components/ui/button'
import { IconButton } from '@/shell/layout/icon-button'
import { PageHeader } from '@/shell/layout/page-header'
import { useShellNavigate } from '@/shell/router'
import { RoomDialog } from './room-dialog'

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
        base="/studio"
        actions={(room) => <RoomActions room={room} />}
        empty="新建一个房间，就可以开始直播"
      />
    </>
  )
}

function RoomActions({ room }: { room: Room }) {
  const update = useUpdateRoomMutation()
  const remove = useDeleteRoomMutation()
  return (
    <>
      <RoomDialog
        room={room}
        trigger={<IconButton label={`编辑 ${room.name}`} icon={PencilIcon} />}
        onSubmit={(values) => update.mutateAsync({ id: room.id, ...values })}
      />
      <ConfirmDialog
        trigger={
          <IconButton
            label={`删除 ${room.name}`}
            icon={Trash2Icon}
            disabled={isActive(room)}
          />
        }
        title={`删除“${room.name}”？`}
        description="观众将无法再打开这个房间，它的回放也会一起删除，不能恢复。"
        action="删除"
        onConfirm={() => remove.mutate(room.id)}
      />
    </>
  )
}
