import { createFileRoute } from '@tanstack/react-router'
import { RoomManager } from '@/features/studio/room-manager'

export const Route = createFileRoute('/studio/')({ component: RoomManager })
