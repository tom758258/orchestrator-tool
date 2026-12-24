import { useI18n } from './i18n/I18nProvider'
import type { OutputStep } from './workflow'
import { useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import type { EChartsType } from 'echarts/core'
import ChartPlot from './ChartPlot'
import ChartPanelView from './ChartPanelView'
import { chartLoadGroups, chartNeedsLoad, createPageChartData, type ChartChangeSettings, type PageChartData } from './chartData'
import { invoke } from '@tauri-apps/api/core'
import { chartSupportsLive, chartRawOutputs, chartRequiredOutputs, canRemoveChartOutput, changeChartOutput, definitionNumericNames, minimumChartOutputs, type ChartPanel } from './chartPanels'
import { statisticalRequestKey, type BoxPlotDto, type HistogramDto, type StatisticalDto } from './chartStatistics'

type ChartSeriesResponse = { run_id: number; page: string; start_row: number; row_count: number; series: Record<string, number[]> }

const CHART_SERIES_CHUNK_ROWS = 25_000
const EMPTY_DATA = createPageChartData()
const EMPTY_OUTPUTS: OutputStep[] = []
type StatisticalState = { key: string; response?: StatisticalDto; error?: string }
type SeriesSource = { runId: number | null; page: string; outputs: string; cache: Map<string, PageChartData> }
type SeriesReadState = SeriesSource & { errors: ReadonlyMap<string, { message: string }> }
type SeriesLoader = { source: SeriesSource; retry: (names: readonly string[]) => boolean }

function sameSeriesSource(a: SeriesSource | null | undefined, b: SeriesSource) {
  return !!a && a.runId === b.runId && a.page === b.page && a.outputs === b.outputs && a.cache === b.cache
}

export default function ResultChart({ runId, revision, rowCount, numericNames, timestampNames, outputs, panels, onPanelsChange, page, chartData, portalSlots, onSavingChange, running, changeSettings, fitData, draftPages, editDraft = false, templateDefinition = false, locate, onFollowChart }: {
  runId: number | null
  revision: number
  rowCount: number
  page: string
  chartData: Map<string, PageChartData>
  portalSlots: ReadonlyMap<number, HTMLElement>
  onSavingChange: (saving: boolean) => void
  panels: ChartPanel[]
  onPanelsChange: (panels: ChartPanel[]) => void
  numericNames: string[]
  timestampNames: string[]
  outputs: OutputStep[]
  draftPages?: { name: string; outputs: OutputStep[] }[]
  editDraft?: boolean
  templateDefinition?: boolean
  locate?: { id: number; sequence: number }; onFollowChart?: (persistentId: string) => void
  running: boolean
  changeSettings?: ChartChangeSettings | null
  fitData?: boolean
}) {
  const { t } = useI18n()
  const plots = useRef(new Map<number, EChartsType>())
  const [dataVersion, setDataVersion] = useState(0)
  const [statistical, setStatistical] = useState<Record<number, StatisticalState>>({})
  const scatterXNames = useMemo(() => [...numericNames, ...timestampNames], [numericNames, timestampNames])
  const draftOutputs = draftPages?.find(item => item.name === page)?.outputs ?? EMPTY_OUTPUTS
  const draftNumericNames = definitionNumericNames(draftOutputs)
  const draftTimestampNames = draftOutputs.filter(output => output.value.source === 'timestamp').map(output => output.name)
  const waitingForRunData = runId === null || (running && rowCount === 0)
  const chartViews = useMemo(() => {
    const matchesDraft = (name: string) => draftOutputs.some(current => current.name === name &&
      outputs.some(output => output.id === current.id && output.name === name &&
        JSON.stringify(current.value) === JSON.stringify(output.value)))
    const compatibleNames = numericNames.filter(matchesDraft)
    const compatibleScatterX = [...compatibleNames, ...timestampNames.filter(matchesDraft)]
    return panels.filter(panel => !panel.source && panel.page === page).map(panel => {
      const usesDraft = editDraft || panel.usesDraftPage === true
      const plotNames = usesDraft ? compatibleNames : numericNames
      const selectedOutputs = panel.outputs.filter(name => plotNames.includes(name))
      const unavailableRunData = usesDraft && (selectedOutputs.length !== panel.outputs.length ||
        (panel.type === 'scatter' && panel.scatterXOutput !== null && !compatibleScatterX.includes(panel.scatterXOutput)))
      return { panel, usesDraft, plotNames, selectedOutputs, unavailableRunData }
    })
  }, [panels, page, editDraft, outputs, draftOutputs, numericNames, timestampNames])
  const requestedNames = useMemo(() => runId === null ? [] : [...new Set(chartViews
    .filter(({ panel, unavailableRunData }) => !unavailableRunData && (!running || chartSupportsLive(panel.type)))
    .flatMap(({ panel }) => chartRawOutputs(panel)))].filter(name => scatterXNames.includes(name)),
  [chartViews, running, runId, scatterXNames])
  const data = useMemo(() => {
    if (requestedNames.length === 0) return null
    let local = chartData.get(page)
    if (!local) {
      local = createPageChartData()
      chartData.set(page, local)
    }
    return local
  }, [chartData, page, requestedNames, dataVersion])
  const requestedKey = useMemo(() => JSON.stringify([...requestedNames].sort()), [requestedNames])
  const latestRowCountRef = useRef(rowCount)
  latestRowCountRef.current = rowCount
  const [loadGeneration, setLoadGeneration] = useState(0)
  const [read, setRead] = useState<SeriesReadState | null>(null)
  const seriesSource = { runId, page, outputs: requestedKey, cache: chartData }
  const readState = sameSeriesSource(read, seriesSource) ? read : null
  const retryRef = useRef<SeriesReadState | null>(null)
  const loaderActiveRef = useRef<SeriesLoader | null>(null)
  const statisticalRequests = useMemo(() => runId === null || running ? [] : chartViews
    .filter(({ panel, selectedOutputs, unavailableRunData }) => !unavailableRunData && selectedOutputs.length === panel.outputs.length)
    .map(({ panel }) => ({ panel, key: statisticalRequestKey(runId, panel) }))
    .filter((item): item is { panel: ChartPanel; key: string } => item.key !== null),
  [chartViews, runId, running])
  const statisticalKey = JSON.stringify(statisticalRequests.map(({ panel, key }) => [panel.id, key]))

  useEffect(() => {
    let cancelled = false
    const requests = statisticalRequests
    for (const { panel, key } of requests) {
      setStatistical(current => ({ ...current, [panel.id]: { key } }))
      const command = panel.type === 'histogram' ? 'get_last_run_histogram' : 'get_last_run_box_plot'
      const args = panel.type === 'histogram'
        ? { runId, page, output: panel.outputs[0], mode: panel.histogram.mode, value: panel.histogram.value }
        : { runId, page, outputs: panel.outputs }
      void invoke<HistogramDto | BoxPlotDto>(command, args).then(response => {
        if (!cancelled && response.run_id === runId && response.page === page) {
          setStatistical(current => ({ ...current, [panel.id]: { key, response } }))
        }
      }).catch(error => {
        if (!cancelled) setStatistical(current => ({ ...current,
          [panel.id]: { key, error: String(error) } }))
      })
    }
    return () => { cancelled = true }
  }, [statisticalKey, runId, page])

  useEffect(() => {
    const outputs = JSON.parse(requestedKey) as string[]
    const existing = chartData.get(page)
    const retry = retryRef.current
    retryRef.current = null
    if (outputs.length === 0) {
      chartData.delete(page)
      loaderActiveRef.current = null
      setRead(null)
      return
    }

    const source = { runId, page, outputs: requestedKey, cache: chartData }
    // Explicit Retry clears only this panel's failed dependencies. Keep
    // unrelated failures in place; normal revisions/source changes reload
    // the missing data as before.
    const failures = new Map(retry && sameSeriesSource(retry, source) ? retry.errors : [])
    const publishFailures = () => setRead({ ...source, errors: new Map(failures) })
    publishFailures()
    let cancelled = false
    let caughtUp = false
    const token: SeriesLoader = { source, retry: names => {
      if (cancelled) return false
      for (const name of names) failures.delete(name)
      publishFailures()
      return true
    } }
    loaderActiveRef.current = token
    const local = existing ?? createPageChartData()
    chartData.set(page, local)
    if (local.removeExcept(new Set(outputs))) {
      setDataVersion(version => version + 1)
    }

    async function runLoader() {
      try {
        while (!cancelled) {
          const target = latestRowCountRef.current
          const groups = chartLoadGroups(local, outputs.filter(name => !failures.has(name)), target, CHART_SERIES_CHUNK_ROWS)
          if (groups.length === 0) {
            caughtUp = failures.size === 0
            break
          }
          for (const { startRow, names, limit } of groups) {
            if (cancelled) break
            if (!names.every(name => local.length(name) === startRow)) return
            try {
              const response = await invoke<ChartSeriesResponse>('get_last_run_chart_series', {
                runId, page, outputs: names, startRow, limit,
              })
              if (cancelled) return
              if (response.run_id !== runId || response.page !== page || response.start_row !== startRow) {
                throw new Error(t('app.resultReadMismatch'))
              }
              const tails = names.map(name => response.series[name])
              if (tails.some(tail => !Array.isArray(tail))) throw new Error(t('app.resultReadMismatch'))
              const tailLength = tails[0].length
              if (tailLength === 0 || tailLength > limit || tails.some(tail => tail.length !== tailLength)) throw new Error(t('app.resultReadMismatch'))
              if (!names.every(name => local.length(name) === startRow)) return
              for (let index = 0; index < names.length; index++) {
                if (!local.append(names[index], startRow, tails[index])) return
              }
              setDataVersion(version => version + 1)
            } catch (error) {
              if (cancelled) return
              // A request is atomic across its actual output group. Other
              // groups can still load, and already-complete panels stay clean.
              const fault = { message: String(error) }
              for (const name of names) failures.set(name, fault)
              publishFailures()
            }
          }
          // Each group either appended data or recorded a failure. A retry
          // queued while another group was pending can now be loaded.
        }
      } finally {
        if (loaderActiveRef.current === token) {
          loaderActiveRef.current = null
          if (!cancelled && caughtUp) {
            const latest = latestRowCountRef.current
            if (chartNeedsLoad(local, outputs, latest)) {
              setLoadGeneration(generation => generation + 1)
            }
          }
        }
      }
    }

    void runLoader().then(() => {
      if (!cancelled && failures.size === 0) setRead(null)
    }).catch(error => {
      if (cancelled) return
      const fault = { message: String(error) }
      for (const name of outputs) {
        if (!failures.has(name) && local.length(name) < latestRowCountRef.current) failures.set(name, fault)
      }
      publishFailures()
    })
    return () => { cancelled = true }
  }, [runId, page, requestedKey, chartData, loadGeneration])

  useEffect(() => {
    const outputs = JSON.parse(requestedKey) as string[]
    if (outputs.length === 0 || loaderActiveRef.current !== null) return
    const local = chartData.get(page)
    const behind = local ? chartNeedsLoad(local, outputs, rowCount) : rowCount > 0
    if (behind) setLoadGeneration(generation => generation + 1)
  }, [runId, page, requestedKey, revision, rowCount, chartData])

  return <div className="result-chart-page">

      {chartViews.map(({ panel, usesDraft, plotNames, selectedOutputs, unavailableRunData }) => {
        const target = portalSlots.get(panel.id)
        if (!target) return null
        const waiting = running && !chartSupportsLive(panel.type)
        const visiblePanel = selectedOutputs.length === panel.outputs.length ? panel : { ...panel, outputs: selectedOutputs }
        const xOutput = panel.type === 'scatter'
          ? outputs.find(output => output.name === panel.scatterXOutput) : undefined
        const xTimeFormat = xOutput?.value.source === xOutput?.time_format?.kind ? xOutput?.time_format : undefined
        const statisticKey = runId === null ? null : statisticalRequestKey(runId, visiblePanel)
        const statisticState = statistical[panel.id]
        const statisticReady = statisticKey !== null && statisticState?.key === statisticKey && !!statisticState.response
        const isStatistical = panel.type === 'histogram' || panel.type === 'boxplot'
        const missing = chartRawOutputs(visiblePanel).filter(name => requestedNames.includes(name)
          && (data?.length(name) ?? 0) < rowCount)
        const failedNames = missing.filter(name => readState?.errors.has(name))
        const panelErrors = [...new Set(failedNames.map(name => readState!.errors.get(name)!))]
        const retryPanel = () => {
          if (!readState) return
          const active = loaderActiveRef.current
          // If a different group is still in flight, simply make the failed
          // names eligible again. Do not cancel or duplicate unrelated reads.
          if (active && sameSeriesSource(active.source, readState) && active.retry(failedNames)) return
          retryRef.current = { ...readState,
            errors: new Map([...readState.errors].filter(([name]) => !failedNames.includes(name))) }
          setLoadGeneration(v => v + 1)
        }
        const analysisReady = runId !== null && !waitingForRunData && (isStatistical ? statisticReady : panel.type === 'line' ||
          (data !== null && data.commonLength(chartRequiredOutputs(visiblePanel)) >= rowCount))
        const enoughOutputs = panel.type !== 'combo' || selectedOutputs.length >= 2
        const required = minimumChartOutputs(panel.type)
        const editNames = usesDraft ? draftNumericNames : numericNames
        const editTimestampNames = usesDraft ? draftTimestampNames : timestampNames
        const needsPage = usesDraft && editNames.length < required
        const alternatePages = needsPage ? (draftPages ?? []).map(item => ({
          name: item.name, names: definitionNumericNames(item.outputs),
        })).filter(item => item.names.length >= required) : []
        return createPortal(<ChartPanelView panel={panel} panels={panels} onPanelsChange={onPanelsChange}
          charts={plots.current} numericNames={editNames} timestampNames={editTimestampNames} outputs={usesDraft ? draftOutputs : outputs}
          templateDefinition={templateDefinition}
          expandRequest={locate?.id === panel.id ? locate.sequence : undefined}
          onFollow={onFollowChart && panel.persistentId ? () => onFollowChart(panel.persistentId!) : undefined}
          running={running} hasRows={rowCount > 0} onSavingChange={onSavingChange}
          canExport={!waiting && !unavailableRunData && selectedOutputs.length > 0 && analysisReady && enoughOutputs}>
          {!isStatistical && !waiting && !unavailableRunData && selectedOutputs.length > 0 && readState && missing.length > 0 && <p role={panelErrors.length > 0 ? 'alert' : 'status'}>{panelErrors.length > 0
            ? <>{t('app.resultReadFailed')}{panelErrors.map(error => error.message).join('; ')} <button type="button" onClick={retryPanel}>{t('app.resultReadRetry')}</button></>
            : t('app.resultReadLoading')}</p>}
          <fieldset className="result-chart-outputs" disabled={waiting}>
            <legend>{t("resultChart.outputs")}</legend>
            {needsPage && <p role="status">{t("resultChart.sourceUnavailable")}</p>}
            {alternatePages.length > 0 && <label>{t("backgroundChartPanel.reassignSource")}<select value="" onChange={event => {
              const next = alternatePages.find(item => item.name === event.target.value)
              if (!next) return
              const title = panel.type === 'histogram' && panel.xAxis.title === panel.outputs[0] ? next.names[0]
                : panel.type === 'scatter' && panel.xAxis.title === (panel.scatterXOutput ?? 'Iteration') ? 'Iteration' : panel.xAxis.title
              onPanelsChange(panels.map(item => item.id === panel.id ? { ...item, page: next.name, usesDraftPage: true,
                outputs: next.names.slice(0, required), scatterXOutput: null, xAxis: { ...item.xAxis, title } } : item))
            }}>
              <option value="">{t("resultChart.chooseAvailablePage")}</option>
              {alternatePages.map(item => <option key={item.name} value={item.name}>{item.name}</option>)}
            </select></label>}
            {editNames.map(name => <label key={name}>
              <input type={panel.type === 'histogram' ? 'radio' : 'checkbox'}
                name={panel.type === 'histogram' ? `histogram-output-${panel.id}` : undefined}
                checked={panel.outputs.includes(name)}
                disabled={templateDefinition && panel.type !== 'histogram' && panel.outputs.includes(name) && !canRemoveChartOutput(panel, name, editNames)}
                onChange={event => onPanelsChange(panels.map(item => item.id === panel.id
                  ? changeChartOutput(item, name, event.target.checked, templateDefinition ? editNames : undefined) : item))} />
              {name}
            </label>)}
            {usesDraft && panel.outputs.filter(name => !editNames.includes(name)).map(name => <div key={name}>
              <span>{name} ({t('example.referenceUnavailable')})</span>{' '}
              {panel.type !== 'histogram' && <button type="button" onClick={() => onPanelsChange(panels.map(item => item.id === panel.id
                ? { ...item, outputs: item.outputs.filter(output => output !== name) } : item))}>{t('chartPanelView.remove')}</button>}
            </div>)}
          </fieldset>
          {waiting ? <div className="result-chart-waiting" role="status">
            <p>{t("resultChart.waitingForRunToFinish")}</p>
            <p>{t("resultChart.thisChartDoesNotSupportLiveUpdatesItWill")}</p>
          </div> : waitingForRunData ? <p role="status">{t("resultChart.waitingForRunData")}</p>
            : unavailableRunData ? <p role="status">{t("resultChart.noCompatibleRunData")}</p>
            : selectedOutputs.length === 0 ? <p>{t("resultChart.selectAtLeastOneOutputToDisplayThisChart")}</p>
            : !enoughOutputs ? <p>{t("resultChart.selectAtLeastTwoOutputsForCombo")}</p>
              : isStatistical && statisticState?.key === statisticKey && statisticState.error
                ? <p role="alert">{t("resultChart.couldNotPrepareChart")}{statisticState.error}</p>
                : !analysisReady ? <p role="status">{t("resultChart.preparingChartData")}</p> : (
            <ChartPlot panel={visiblePanel}
              data={data ?? EMPTY_DATA} numericNames={plotNames} charts={plots.current}
              statistical={isStatistical ? statisticState?.response : undefined}
              changeSettings={changeSettings} fitData={fitData} xTimeFormat={xTimeFormat} />
          )}
        </ChartPanelView>, target, panel.id)
      })}
    </div>
}
