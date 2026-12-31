import { MutationCache, QueryCache, QueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'
import { explain } from './explain'
import { HttpError } from './http'

/** The signed-in user; null while signed out. */
export const ME_KEY = ['me']

/** Leads back to the sign-in once the service refuses the session. */
function forgetSession(error: Error) {
  if (error instanceof HttpError && error.code === 'signed_out')
    queryClient.setQueryData(ME_KEY, null)
}

export const queryClient: QueryClient = new QueryClient({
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
    onError: (error, _input, _result, { meta }) => {
      const texts = meta?.texts as Record<string, string> | undefined
      const text = error instanceof HttpError ? texts?.[error.code] : undefined
      toast.error(text ?? explain(error))
      forgetSession(error)
    },
  }),
})
