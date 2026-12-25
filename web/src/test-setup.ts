import { cleanup } from '@testing-library/react'
import { afterEach, beforeEach, vi } from 'vitest'
import { useSeats } from '@/features/stage/seat'
import { queryClient } from '@/shared/lib/query-client'
import { useSession } from '@/shared/lib/session'
import { ME } from '@/test/app'

// Every page needs a session
beforeEach(() => useSession.setState({ token: 't' }))

afterEach(() => {
  cleanup()
  queryClient.clear()
  useSeats.setState({ seats: {} })
  ME.role = 'admin'
  vi.unstubAllGlobals()
  vi.useRealTimers()
})
