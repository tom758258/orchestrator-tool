import { useI18n } from './i18n/I18nProvider'
import { useState, type ReactNode } from 'react'

export default function Collapsible({ title, children, actions, headingActions, className = '', framed = false, disabled = false, expandRequest, onActivate }: {
  title: string; children: ReactNode; actions?: ReactNode; headingActions?: ReactNode; className?: string; framed?: boolean; disabled?: boolean
  expandRequest?: number
  // Called once when the user activates the title or expands the section
  // themselves. Collapsing and programmatic expandRequest never call it.
  onActivate?: () => void
}) {
  const { t } = useI18n()
  const [expanded, setExpanded] = useState(true)
  const [lastExpandRequest, setLastExpandRequest] = useState(expandRequest)
  if (expandRequest !== undefined && expandRequest !== lastExpandRequest) {
    setLastExpandRequest(expandRequest)
    setExpanded(true)
  }
  const heading = <h3><button className="collapse-button" type="button" aria-expanded={expanded}
    aria-label={`${expanded ? t("collapsible.collapse") : t("collapsible.expand")} ${title}`} onClick={() => {
      if (!expanded) onActivate?.()
      setExpanded(value => !value)
    }}>
    {expanded ? '−' : '+'}</button> {onActivate
      ? <button className="collapsible-title-button" type="button" onClick={() => {
          // A title activation on a collapsed section also expands it;
          // either way it is a single activation, never a collapse.
          if (!expanded) setExpanded(true)
          onActivate()
        }}>{title}</button>
      : title}</h3>
  if (framed) return <fieldset className={`output-section ${className}`} role="region" aria-label={title} disabled={disabled}>
    <legend>{heading}</legend>
    {headingActions && <div className="collapsible-framed-metadata">{headingActions}</div>}
    <div hidden={!expanded}>{actions}{children}</div>
  </fieldset>
  return <section className={className} aria-label={title}>
    <div className="section-header">
      {heading}
      {actions}
    </div>
    <div hidden={!expanded}>{children}</div>
  </section>
}
