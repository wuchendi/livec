import { explain } from '@/shared/lib/explain'
import { Notice } from './notice'
import { Button } from './ui/button'

interface Props {
  title: string
  error: Error
  onRetry: () => unknown
}

/** Stands in for content that could not be loaded. */
export const LoadError = ({ title, error, onRetry }: Props) => (
  <Notice title={title} description={explain(error)}>
    <Button variant="outline" onClick={() => void onRetry()}>
      重试
    </Button>
  </Notice>
)
