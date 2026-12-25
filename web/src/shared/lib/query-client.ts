import { MutationCache, QueryCache, QueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'
import { explain } from './explain'
import { HttpError } from './http'
import { useSession } from './session'

/** Leads back to the sign-in once the service refuses the session. */
function forgetSession(error: Error) {
  if (error instanceof HttpError && error.status === 401)
    useSession.getState().setToken('')
}

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 2000,
      // Asking again does not change a refusal
      retry: (failures, error) =>
        failures < 1 && !(error instanceof HttpError && error.status < 500),
    },
  },
  queryCache: new QueryCache({ onError: forgetSession }),
  mutationCache: new MutationCache({
    onError: (error) => {
      toast.error(explain(error))
      forgetSession(error)
    },
  }),
})
