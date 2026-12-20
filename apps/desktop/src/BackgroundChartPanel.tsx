import { useI18n } from './i18n/I18nProvider'
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { EChartsType } from 'echarts/core'
import ChartPlot from './ChartPlot'
import ChartPanelView from './ChartPanelView'
import { useChartDialog } from './chartDialog'
import { createPageChartData } from './chartData'
import { backgroundAxisTitle, chartSupportsZoom, type ChartPanel } from './chartPanels'
import type { BackgroundConfig } from './workflow'
import { backgroundPlotData, type BackgroundChartSeries, type BackgroundDataset } from './backgroundChartData'

const EMPTY_DATA = createPageChartData()
type Selection = { backgroundId: string; datasetId: string }
export type BackgroundChartSelections = Map<number, Selection>

function SourceSettingsDialog({ children, onClose }: { children: ReactNode; onClose: () => void }) {
  const { t } = useI18n()
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const element = dialog.current!
    element.showModal()
    return () => { if (element.open) element.close() }
  }, [])
  return <dialog ref={dialog} className="chart-settings-dialog source-settings-dialog"
    aria-label={t("backgroundChartPanel.sourceSettings")} onClose={event => {
      // StrictMode effect cleanup may queue a close event before showModal reopens.
      if (!event.currentTarget.open && event.currentTarget.isConnected) onClose()
    }}>
    <div className="chart-settings-content">
      <h3>{t("backgroundChartPanel.sourceSettings")}</h3>
      {children}
      <div className="chart-settings-actions">
        <button className="action-button" type="button" onClick={onClose}>{t("backgroundChartPanel.close")}</button>
      </div>
    </div>
  </dialog>
}

export default function BackgroundChartPanel({ panel, panels, onPanelsChange, runId, backgrounds, validBackgrounds, datasets,
  running, selections, onSavingChange, definitionBackgrounds, expandRequest, onFollowChart }: {
  panel: ChartPanel; panels: ChartPanel[]; onPanelsChange: (panels: ChartPanel[]) => void
  runId: number; backgrounds: BackgroundConfig[]; validBackgrounds: BackgroundConfig[]
  datasets: BackgroundDataset[]; running: boolean; definitionBackgrounds?: BackgroundConfig[]
  selections: BackgroundChartSelections; onSavingChange: (saving: boolean) => void
  expandRequest?: number; onFollowChart?: (persistentId: string) => void
}) {
  const { t } = useI18n()
  const source = panel.source!
  const charts = useRef(new Map<number, EChartsType>())
  const pendingQuery = useRef<Promise<BackgroundChartSeries> | null>(null)
  const [datasetId, setDatasetId] = useState(() => {
    const selected = selections.get(panel.id)
    return selected?.backgroundId === source.background_id ? selected.datasetId : null
  })
  const [range, setRange] = useState<{ min: number; max: number } | null>(null)
  const [series, setSeries] = useState<BackgroundChartSeries | null>(null)
  const [error, setError] = useState<string | null>(null)
  const sourceSettings = useChartDialog(`source:${panel.id}`)
  const [previousSource, setPreviousSource] = useState(source)
  // Adjust before committing the render so the query effect never sees a
  // new Background with the previous Dataset or an obsolete viewport.
  if (previousSource.background_id !== source.background_id ||
      previousSource.field !== source.field || previousSource.x_axis !== source.x_axis) {
    setPreviousSource(source)
    if (previousSource.background_id !== source.background_id) setDatasetId(null)
    setRange(null)
    setSeries(null)
    setError(null)
  }
  const sourceDatasets = datasets.filter(dataset => dataset.background_id === source.background_id && dataset.tool_kind !== 'serial')
  const runDefinition = backgrounds.find(background => background.id === source.background_id)
  const definition = definitionBackgrounds === undefined ? runDefinition
    : definitionBackgrounds.find(background => background.id === source.background_id)
  const field = source.field
  const runField = runDefinition?.scopes_measurements?.find(item => item.id === field)
  const draftField = definition?.scopes_measurements?.find(item => item.id === field)
  const matchesRun = definitionBackgrounds === undefined ||
    (definition !== undefined && runDefinition !== undefined && definition.tool_instance_id === runDefinition.tool_instance_id &&
      (draftField ? JSON.stringify(draftField) === JSON.stringify(runField)
        : field === 'value' && !definition.scopes_measurements?.length && !runDefinition.scopes_measurements?.length))
  const available = sourceDatasets.filter(dataset => matchesRun && (dataset.fields?.length
    ? dataset.fields.includes(source.field) : source.field === 'value'))
  // Never query a historical capture that lacks the selected Measurement.
  const activeDatasetId = available.some(dataset => dataset.id === datasetId) ? datasetId : null
  const fields = definition?.scopes_measurements?.map(field => field.id) ?? []
  if (definition && fields.length === 0 && source.field !== 'value' && definitionBackgrounds !== undefined) fields.push('value')
  const sourceIsValid = validBackgrounds.some(background => background.id === source.background_id)
  const waiting = running && panel.type !== 'line'
  const onRangeChange = useCallback((next: { min: number; max: number } | null) => {
    setRange(current => current?.min === next?.min && current?.max === next?.max ? current : next)
  }, [])
  function selectDataset(id: string | null) {
    if (id === datasetId) return
    setDatasetId(id); setSeries(null); setRange(null)
    if (id) selections.set(panel.id, { backgroundId: source.background_id, datasetId: id })
    else selections.delete(panel.id)
  }
  useEffect(() => {
    if (activeDatasetId === null && available.length > 0) selectDataset(available.at(-1)!.id)
  }, [activeDatasetId, datasets, matchesRun, source.background_id, source.field])
  const minimum = (chartSupportsZoom(panel.type) ? range?.min : undefined) ?? panel.xAxis.min
  const maximum = (chartSupportsZoom(panel.type) ? range?.max : undefined) ?? panel.xAxis.max
  // Backend validates a finite query. Open bounds are represented by finite numeric extremes.
  useEffect(() => {
    let cancelled = false
    let timer: ReturnType<typeof setTimeout> | undefined
    setSeries(current => current ? { ...current, points: [], returned_count: 0, raw_limit_exceeded: false } : null); setError(null)
    if (!activeDatasetId || waiting) return
    const query = async () => {
      try {
        // Let an older request finish before asking for the latest viewport.
        // Rapid Zoom changes must not queue obsolete scans behind other Charts.
        await pendingQuery.current?.catch(() => undefined)
        if (cancelled) return
        const request = invoke<BackgroundChartSeries>('get_background_chart_series', {
          runId, backgroundId: source.background_id, datasetId: activeDatasetId,
          query: { field: source.field, x_axis: source.x_axis, chart_type: panel.type, point_budget: 2000,
            raw: panel.type === 'line' && panel.showAllRawData,
            range: minimum === null && maximum === null ? null : { min: minimum ?? -Number.MAX_VALUE, max: maximum ?? Number.MAX_VALUE } },
        })
        pendingQuery.current = request
        const result = await request
        if (cancelled) return
        setSeries(result); setError(null)
      } catch (reason) { if (!cancelled) { setSeries(null); setError(String(reason)) } }
      if (!cancelled && running) timer = setTimeout(() => void query(), 250)
    }
    void query()
    return () => { cancelled = true; clearTimeout(timer) }
  }, [runId, source.background_id, source.field, source.x_axis, activeDatasetId, panel.type, panel.showAllRawData, minimum, maximum, running, waiting])
  const bounded = useMemo(() => ({ ...backgroundPlotData(series?.points ?? [], series?.domain ?? null, t), onRangeChange }), [series, onRangeChange, t])
  return <ChartPanelView panel={panel} panels={panels} onPanelsChange={onPanelsChange} charts={charts.current}
    numericNames={['value']} running={running} hasRows={(series?.total_count ?? 0) > 0}
    rawLimit={series?.raw_limit} canExport={!!activeDatasetId && !waiting && !error && !!series?.returned_count && !series.raw_limit_exceeded}
    onSavingChange={onSavingChange} onSourceSettings={sourceSettings.open} expandRequest={expandRequest}
    onFollow={onFollowChart && panel.persistentId ? () => onFollowChart(panel.persistentId!) : undefined}>
    {sourceSettings.active && <SourceSettingsDialog onClose={sourceSettings.close}>
    <div className="result-chart-source-info source-settings-source">
      <strong>{t("backgroundChartPanel.dataSource")}</strong>
      <span className="result-chart-source-badge result-chart-source-background">{t("backgroundChartPanel.background")}</span>
      <span className="result-chart-page-badge">{t("backgroundChartPanel.source")}{source.background_id}</span>
    </div>
    <p className="chart-settings-help">{t("backgroundChartPanel.chooseACapturedDatasetAndTheXAxisData")}</p>
    {!sourceIsValid && <>
      <p role="alert">{t("backgroundChartPanel.thisBackgroundIsNoLongerAvailableInTheCurrent")}{validBackgrounds.length
        ? t("backgroundChartPanel.reassignItToAValidBackgroundBelow") : t("backgroundChartPanel.removeThisChartOrRestoreAnAvailableSourceFor")}</p>
      {validBackgrounds.length > 0 && <label className="chart-settings-field">{t("backgroundChartPanel.reassignSource")}<select value="" onChange={event => {
          const backgroundId = event.target.value
          if (!backgroundId) return
          selectDataset(null)
          onPanelsChange(panels.map(item => item.id === panel.id ? { ...item, source: { ...source,
            background_id: backgroundId, field: validBackgrounds.find(background => background.id === backgroundId)
              ?.scopes_measurements?.[0]?.id ?? 'value' } } : item))
        }}>
          <option value="">{t("backgroundChartPanel.chooseAnAvailableBackground")}</option>
          {validBackgrounds.map(background => <option key={background.id} value={background.id}>{background.id}</option>)}
        </select>
      </label>}
    </>}
    <label className="chart-settings-field">{t("backgroundChartPanel.captureDataset")}<select value={activeDatasetId ?? ''} onChange={event => selectDataset(event.target.value || null)}>
      <option value="">{t("backgroundChartPanel.waitingForCapturedData")}</option>
      {available.map(dataset => <option key={dataset.id} value={dataset.id}>{dataset.id} · {dataset.row_count} {t("backgroundChartPanel.samples")}</option>)}
    </select></label>
    {fields.length > 0 && <label className="chart-settings-field">{t("backgroundChartPanel.measurement")}<select aria-label={t("backgroundChartPanel.backgroundChartMeasurement")} value={source.field} onChange={event => {
        setRange(null); setSeries(null)
        onPanelsChange(panels.map(item => item.id === panel.id
          ? { ...item, source: { ...source, field: event.target.value } } : item))
      }}>
        {!fields.includes(source.field) && <option value={source.field} disabled>{source.field} ({t('example.referenceUnavailable')})</option>}
        {fields.map(field => <option key={field} value={field}>{field}</option>)}
      </select>
    </label>}
    <label className="chart-settings-field">{t("backgroundChartPanel.xAxisData")}<select value={source.x_axis} onChange={event => {
      const axis = event.target.value as typeof source.x_axis
      if (axis === source.x_axis) return
      setRange(null); setSeries(null)
      onPanelsChange(panels.map(item => item.id === panel.id ? { ...item, source: { ...source, x_axis: axis },
        xAxis: { ...item.xAxis, min: null, max: null, interval: null,
          title: item.xAxis.title === backgroundAxisTitle(source.x_axis) ? backgroundAxisTitle(axis) : item.xAxis.title } } : item))
    }}><option value="elapsed">{t("backgroundChartPanel.elapsedTime")}</option><option value="timestamp">{t("backgroundChartPanel.timestamp")}</option><option value="index">{t("backgroundChartPanel.sampleIndex")}</option></select></label>
    </SourceSettingsDialog>}
    {waiting ? <p role="status">{t("backgroundChartPanel.waitingForRunToFinishOnlyLineUpdatesDuring")}</p>
      : !activeDatasetId ? <p role="status">{!matchesRun || sourceDatasets.length && !available.length
        ? t("backgroundChartPanel.noCompatibleDataset") : t("backgroundChartPanel.waitingForCapturedData2")}</p>
      : <>
        {error && <p role="alert">{t("backgroundChartPanel.couldNotPrepareChart")}{error}</p>}
        {series && <section className="chart-info-summary" aria-label={t("backgroundChartPanel.dataSummary")}>
          <h4>{t("backgroundChartPanel.dataSummary")}</h4>
          <dl>
            <div><dt>{t("backgroundChartPanel.totalSamples")}</dt><dd>{series.total_count.toLocaleString()}</dd></div>
            <div><dt>{t("backgroundChartPanel.inRange")}</dt><dd>{series.visible_count.toLocaleString()}</dd></div>
            <div><dt>{t("backgroundChartPanel.plotted")}</dt><dd>{series.returned_count.toLocaleString()}</dd></div>
          </dl>
          {!series.raw_limit_exceeded && <p className="chart-info-note">{series.sampled
            ? t("backgroundChartPanel.representativeSamples") : t("backgroundChartPanel.allVisibleSamplesPlotted")}</p>}
        </section>}
        {series?.raw_limit_exceeded && <p role="alert">{t("backgroundChartPanel.thisRangeContains")}{series.visible_count.toLocaleString()} {t("backgroundChartPanel.samplesShowAllRawDataSupportsAtMost")}{series.raw_limit.toLocaleString()}{t("backgroundChartPanel.narrowZoomOrTurnOffShowAllRawData")}</p>}
        {!series && !error && <p role="status">{t("backgroundChartPanel.preparingChartData")}</p>}
        <ChartPlot key={`${runId}:${source.background_id}:${source.field}:${activeDatasetId}:${source.x_axis}`} panel={panel} data={EMPTY_DATA}
          numericNames={['value']} charts={charts.current} bounded={bounded} />
      </>}
  </ChartPanelView>
}
