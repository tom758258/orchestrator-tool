import { useI18n } from './i18n/I18nProvider'
import { useState, type ReactNode } from 'react'

export default function Collapsible({ title, children, actions, headingActions, className = '', framed = false, disabled = false, expandRequest }: {
  title: string; children: ReactNode; actions?: ReactNode; headingActions?: ReactNode; className?: string; framed?: boolean; disabled?: boolean
  expandRequest?: number
}) {
  const { t } = useI18n()
  const [expanded, setExpanded] = useState(true)
  const [lastExpandRequest, setLastExpandRequest] = useState(expandRequest)
  if (expandRequest !== undefined && expandRequest !== lastExpandRequest) {
    setLastExpandRequest(expandRequest)
    setExpanded(true)
  }
  const heading = <h3><button className="collapse-button" type="button" aria-expanded={expanded}
    aria-label={`${expanded ? t("collapsible.collapse") : t("collapsible.expand")} ${title}`} onClick={() => setExpanded(value => !value)}>
    {expanded ? '−' : '+'}</button> {title}</h3>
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
