import { useLayoutEffect, useState } from 'react'
import { useI18n } from '../i18n/I18nProvider'
import { useText } from './bridge'
import ChartSettings from '../ChartSettings'
import { useChartDialog } from '../chartDialog'
import { addBackgroundChartPanel, addChartPanel, backgroundAxisTitle, ensureChartIds, MAX_CHARTS, nextChartPanelId, type ChartPanel } from '../chartPanels'
import type { WorkflowDraft } from '../templateDraft'
import { outputPages } from '../workflow'

export default function ExampleCharts({ workflow, panels, include, onInclude, onChange, disabled, isBusy, locate, onLocated }: {
  workflow: WorkflowDraft; panels: ChartPanel[]; include: boolean; onInclude: (value: boolean) => void
  onChange: (panels: ChartPanel[]) => void; disabled: boolean; isBusy: () => boolean; locate?: { id: string; sequence: number } | null; onLocated: (sequence: number) => void
}) {
  const { t } = useI18n()
  const label = useText()
  const [selected, select] = useState('')
  const [settings, setSettings] = useState<string | null>(null)
  const dialog = useChartDialog('template')
  const openSettings = (id: string) => {
    if (!disabled && !isBusy() && dialog.open()) setSettings(id)
  }
  const closeSettings = () => {
    setSettings(null)
    dialog.close()
  }
  const pages = outputPages(workflow.workflow.steps)
  const backgrounds = (workflow.backgrounds ?? []).filter(background => workflow.tool_instances.some(tool => tool.id === background.tool_instance_id && tool.tool !== 'serial'))
  const numeric = (page: string) => pages.find(item => item.name === page)?.outputs.filter(output => output.value.source !== 'timestamp' &&
    (output.value.source !== 'literal' || typeof output.value.value === 'number')).map(output => output.name) ?? []
  const sources = [...pages.filter(page => numeric(page.name).length).map(page => ({ id: 'page:' + page.name, label: page.name, page: page.name })),
    ...backgrounds.map(background => ({ id: 'bg:' + background.id, label: background.id, background }))]
  const source = sources.find(item => item.id === selected) ?? sources[0]
  const panel = panels.find(item => item.persistentId === settings)
  const update = (next: ChartPanel[]) => { if (!disabled && !isBusy()) onChange(ensureChartIds(next)) }
  const patch = (id: number, next: Partial<ChartPanel>) => update(panels.map(item => item.id === id ? { ...item, ...next } : item))
  useLayoutEffect(() => {
    if (settings !== null && !panel) {
      closeSettings()
      return
    }
    if (!locate) return
    if (!include || !panels.some(item => item.persistentId === locate.id)) {
      onLocated(locate.sequence)
      return
    }
    // Preserve the existing A→B handoff only within Template settings.
    // Other dialog owners must not be replaced by a Locate request.
    if (dialog.active && panel && panel.persistentId !== locate.id) return
    if (dialog.occupied && !dialog.active) {
      onLocated(locate.sequence)
      return
    }
    Array.from(document.querySelectorAll<HTMLElement>('[data-example-chart]')).find(node => node.dataset.exampleChart === locate.id)?.scrollIntoView?.({ block: 'nearest' })
    if (!dialog.active) openSettings(locate.id)
    onLocated(locate.sequence)
  }, [locate, panel, panels, include, disabled, isBusy, dialog.active, dialog.occupied, onLocated])
  return <section className="result-chart" aria-label={label('templateChartSettings')}>
    <h3>{label('templateChartSettings')}</h3>
    <p>{label('templateChartsHelp')}</p>
    <fieldset disabled={disabled}>
      <label><input type="checkbox" checked={include} onChange={event => { if (!isBusy()) onInclude(event.target.checked) }} />{t('outputCharts.saveChartsWithTemplate')}</label>
      <label>{label('source')}<select value={source?.id ?? ''} onChange={event => select(event.target.value)}>
        {!sources.length && <option value="">{t('outputCharts.noAvailableSources')}</option>}{sources.map(item => <option key={item.id} value={item.id}>{item.label}</option>)}
      </select></label>
      <button type="button" disabled={!source || panels.length >= MAX_CHARTS} onClick={() => {
        if (!source) return
        update('background' in source ? addBackgroundChartPanel(panels, source.background.id, source.background.scopes_measurements?.[0]?.id ?? 'value') : addChartPanel(panels, source.page, numeric(source.page)))
      }}>{t('outputCharts.addChart')}</button>
      {panels.map((item, index) => <section className="result-chart-panel" key={item.id} data-example-chart={item.persistentId}>
        <h4>{item.title || t('chartPanelView.chart', { value1: index + 1 })}</h4>
        <p>{item.source?.background_id ?? item.page} · {item.source?.field ?? item.outputs.join(', ')}</p>
        {item.source && <><label>{label('source')}<select value={item.source.background_id} onChange={e => {
          const background = backgrounds.find(bg => bg.id === e.target.value)
          if (background && item.source) patch(item.id, { source: { ...item.source, background_id: background.id, field: background.scopes_measurements?.[0]?.id ?? 'value' } })
        }}>
          {!backgrounds.some(bg => bg.id === item.source?.background_id) && <option value={item.source.background_id}>{item.source.background_id} ({label('referenceUnavailable')})</option>}
          {backgrounds.map(bg => <option key={bg.id}>{bg.id}</option>)}
        </select></label>
          {!!backgrounds.find(bg => bg.id === item.source?.background_id)?.scopes_measurements?.length && <label>{t('backgroundChartPanel.measurement')}<select value={item.source.field} onChange={e => item.source && patch(item.id, { source: { ...item.source, field: e.target.value } })}>{backgrounds.find(bg => bg.id === item.source?.background_id)?.scopes_measurements?.map(field => <option key={field.id}>{field.id}</option>)}</select></label>}
          <label>{t('backgroundChartPanel.xAxisData')}<select value={item.source.x_axis} onChange={e => {
            if (!item.source) return
            const axis = e.target.value as typeof item.source.x_axis
            patch(item.id, { source: { ...item.source, x_axis: axis }, xAxis: { ...item.xAxis, min: null, max: null, interval: null, title: item.xAxis.title === backgroundAxisTitle(item.source.x_axis) ? backgroundAxisTitle(axis) : item.xAxis.title } })
          }}><option value="elapsed">{t('backgroundChartPanel.elapsedTime')}</option><option value="timestamp">{t('backgroundChartPanel.timestamp')}</option><option value="index">{t('backgroundChartPanel.sampleIndex')}</option></select></label>
        </>}
        {!item.source && numeric(item.page).length > 0 && <fieldset><legend>{label('source')}</legend>{numeric(item.page).map(name => <label key={name}><input type={item.type === 'histogram' ? 'radio' : 'checkbox'}
          name={item.type === 'histogram' ? `template-histogram-output-${item.id}` : undefined}
          checked={item.outputs.includes(name)}
          disabled={item.type !== 'histogram' && item.outputs.includes(name) && item.outputs.length <= (item.type === 'combo' ? 2 : 1)}
          onChange={e => {
            if (item.type === 'histogram') {
              patch(item.id, { outputs: [name], xAxis: item.xAxis.title === item.outputs[0] ? { ...item.xAxis, title: name } : item.xAxis })
            } else if (e.target.checked !== item.outputs.includes(name)) {
              const outputs = e.target.checked ? [...item.outputs, name] : item.outputs.filter(value => value !== name)
              if (outputs.length >= (item.type === 'combo' ? 2 : 1) || e.target.checked) patch(item.id, { outputs })
            }
          }} />{name}</label>)}</fieldset>}
        <button type="button" disabled={dialog.occupied} onClick={() => { if (item.persistentId) openSettings(item.persistentId) }}>{t('chartPanelView.settings')}</button>
        <button type="button" disabled={index === 0} onClick={() => { const next = [...panels]; [next[index - 1], next[index]] = [next[index], next[index - 1]]; update(next) }}>{label('up')}</button>
        <button type="button" disabled={index + 1 === panels.length} onClick={() => { const next = [...panels]; [next[index + 1], next[index]] = [next[index], next[index + 1]]; update(next) }}>{label('down')}</button>
        <button type="button" disabled={panels.length >= MAX_CHARTS} onClick={() => update([...panels.slice(0, index + 1), { ...structuredClone(item), id: nextChartPanelId(panels), persistentId: undefined }, ...panels.slice(index + 1)])}>{label('duplicate')}</button>
        <button type="button" aria-label={t('chartPanelView.removeChart', { value1: index + 1 })} onClick={() => update(panels.filter(chart => chart.id !== item.id))}>{t('chartPanelView.remove')}</button>
      </section>)}
    </fieldset>
    {panel && dialog.active && <ChartSettings key={panel.persistentId} panel={panel} outputs={pages.find(page => page.name === panel.page)?.outputs ?? []} numericNames={panel.source ? ['value'] : numeric(panel.page)} scatterXNames={panel.source ? ['value'] : [...numeric(panel.page), ...(pages.find(page => page.name === panel.page)?.outputs.filter(output => output.value.source === 'timestamp').map(output => output.name) ?? [])]}
      running={false} hasRows={false} templateDefinition onClose={closeSettings} onApply={value => { patch(panel.id, { ...value, outputs: value.type === 'histogram' ? panel.outputs.slice(0, 1) : panel.outputs }); closeSettings() }} />}
  </section>
}
