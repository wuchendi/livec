import { createFileRoute } from '@tanstack/react-router'
import { RoomTable } from '@/features/rooms/room-table'
import { PageHeader } from '@/shared/components/shell/layout/page-header'

export const Route = createFileRoute('/')({ component: Home })

function Home() {
  return (
    <>
      <PageHeader title="直播间" />
      <RoomTable
        scope="watch"
        base="/rooms"
        empty="主播创建房间后会显示在这里"
      />
    </>
  )
}
