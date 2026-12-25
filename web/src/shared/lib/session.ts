import { create } from 'zustand'
import { persist } from 'zustand/middleware'

interface Session {
  /** Empty while nobody is signed in. */
  token: string
  setToken: (token: string) => void
}

/** The operator's sign-in. The service ends it after 7 days. */
export const useSession = create<Session>()(
  persist((set) => ({ token: '', setToken: (token) => set({ token }) }), {
    name: 'livec-session',
  }),
)
