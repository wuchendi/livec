import { cleanup } from '@testing-library/react'
import { afterEach, vi } from 'vitest'
import { queryClient } from '@/shared/lib/query-client'
import { ME, SESSION } from '@/test/app'

afterEach(() => {
  cleanup()
  queryClient.clear()
  SESSION.isOpen = true
  ME.role = 'admin'
  vi.unstubAllGlobals()
  vi.useRealTimers()
})
