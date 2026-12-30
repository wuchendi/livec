import { cleanup, configure } from '@testing-library/react'
import { afterEach, vi } from 'vitest'
import { queryClient } from '@/shared/lib/query-client'
import { ME, SESSION } from '@/test/app'

// The first wait in a file includes loading the page
configure({ asyncUtilTimeout: 4000 })

afterEach(() => {
  cleanup()
  queryClient.clear()
  SESSION.isOpen = true
  ME.role = 'admin'
  vi.unstubAllGlobals()
  vi.useRealTimers()
})
