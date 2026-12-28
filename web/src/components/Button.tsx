import { motion } from 'motion/react'
import type { ReactNode } from 'react'
import styles from './Button.module.css'
import { usePress } from './usePress'

interface ButtonProps {
  children: ReactNode
  look: 'primary' | 'outline'
  className?: string | undefined
}

export function LinkButton({ children, look, className = '', href }: ButtonProps & { href: string }) {
  return (
    <motion.a href={href} className={`${styles.button} ${styles[look]} ${className}`} {...usePress('button')}>
      {children}
    </motion.a>
  )
}

interface ActionButtonProps extends ButtonProps {
  onClick: () => void
  disabled?: boolean
  'aria-expanded'?: boolean
  'aria-controls'?: string
}

export function ActionButton({ children, look, className = '', ...rest }: ActionButtonProps) {
  return (
    <motion.button
      type="button"
      className={`${styles.button} ${styles[look]} ${className}`}
      {...rest}
      {...usePress('button')}
    >
      {children}
    </motion.button>
  )
}
