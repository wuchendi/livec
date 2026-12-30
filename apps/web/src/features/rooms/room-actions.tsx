import { CircleStopIcon, PencilIcon, Trash2Icon } from 'lucide-react'
import { ConfirmDialog } from '@/shared/components/confirm-dialog'
import { IconButton } from '@/shared/components/shell/layout/icon-button'
import type { Room } from './api'
import {
  isActive,
  useDeleteRoomMutation,
  useEndBroadcastMutation,
  useUpdateRoomMutation,
} from './api'
import { InvitationsDialog } from './invitations'
import { RoomDialog } from './room-dialog'

/** Buttons for editing and deleting a room in a list. */
export function RoomActions({ room }: { room: Room }) {
  const update = useUpdateRoomMutation()
  const remove = useDeleteRoomMutation()
  return (
    <>
      {room.access === 'private' && <InvitationsDialog room={room} />}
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

/** Lets an admin stop the broadcast of somebody else. */
export function StopAction({ room }: { room: Room }) {
  const end = useEndBroadcastMutation()
  return (
    <ConfirmDialog
      trigger={
        <IconButton
          label={`停播 ${room.name}`}
          icon={CircleStopIcon}
          disabled={!isActive(room)}
        />
      }
      title={`停止“${room.name}”的直播？`}
      description="推流会立即断开，主播会看到是管理员停止的。主播之后仍然可以重新开播，要阻止的话请封禁账号。"
      action="停播"
      onConfirm={() => end.mutate(room.id)}
    />
  )
}
