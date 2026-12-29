import { createFileRoute } from '@tanstack/react-router'
import { RequireRole } from '@/features/auth/require-role'
import { RoomActions, StopAction } from '@/features/rooms/room-actions'
import { RoomTable } from '@/features/rooms/room-table'
import { PageHeader } from '@/shared/components/shell/layout/page-header'

export const Route = createFileRoute('/manage')({
  component: () => (
    <RequireRole roles={['admin']} title="房间管理">
      <PageHeader title="房间管理" />
      <RoomTable
        scope="all"
        base="/rooms"
        empty="主播创建房间后会显示在这里"
        actions={(room) => (
          <>
            <StopAction room={room} />
            <RoomActions room={room} />
          </>
        )}
      />
    </RequireRole>
  ),
})
