import { createFileRoute } from '@tanstack/react-router'
import { RoomCards } from '@/features/rooms/room-cards'
import { PageHeader } from '@/shared/components/shell/layout/page-header'

export const Route = createFileRoute('/')({ component: Home })

function Home() {
  return (
    <>
      <PageHeader title="直播间" />
      <RoomCards />
    </>
  )
}
