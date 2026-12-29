import { useSyncExternalStore } from 'react'

const listeners = new Set<() => void>()

function subscribe(listener: () => void) {
  listeners.add(listener)
  // The user may come back from the settings of the browser
  window.addEventListener('focus', listener)
  return () => {
    listeners.delete(listener)
    window.removeEventListener('focus', listener)
  }
}

const read = () =>
  'Notification' in window ? Notification.permission : 'unsupported'

/** Whether this browser may show notifications. */
export const usePermission = () => useSyncExternalStore(subscribe, read)

/** Asks the user; browsers allow that only after a click. */
export async function requestPermission() {
  await Notification.requestPermission()
  for (const listener of listeners) listener()
}
