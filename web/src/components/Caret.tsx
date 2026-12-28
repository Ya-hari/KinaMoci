import styles from './Caret.module.css'

export function Caret({ className = '' }: { className?: string | undefined }) {
  return <span className={`${styles.caret} ${className}`} />
}
