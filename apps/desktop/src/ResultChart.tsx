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
type StatisticalState = { key: string; response?: StatisticalDto; error?: string }

export default function ResultChart({ runId, revision, rowCount, numericNames, timestampNames, outputs, panels, onPanelsChange, page, chartData, portalSlots, onSavingChange, running, changeSettings, fitData, definitionOutputs, definitionPages, templateDefinition = false, locate }: {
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
  definitionOutputs?: OutputStep[]
  definitionPages?: { name: string; outputs: OutputStep[] }[]
  templateDefinition?: boolean
  locate?: { id: number; sequence: number }
  running: boolean
  changeSettings?: ChartChangeSettings | null
  fitData?: boolean
}) {
  const { t } = useI18n()
  const plots = useRef(new Map<number, EChartsType>())
  const [dataVersion, setDataVersion] = useState(0)
  const [statistical, setStatistical] = useState<Record<number, StatisticalState>>({})
  const scatterXNames = useMemo(() => [...numericNames, ...timestampNames], [numericNames, timestampNames])
  const editNames = definitionOutputs === undefined ? numericNames : definitionNumericNames(definitionOutputs)
  const editTimestampNames = definitionOutputs === undefined ? timestampNames : definitionOutputs.filter(output => output.value.source === 'timestamp').map(output => output.name)
  const waitingForRunData = runId === null || (running && rowCount === 0)
  const localPanels = useMemo(() => panels.filter(panel => !panel.source && panel.page === page), [panels, page])
  const loadingPanels = useMemo(() => localPanels.filter(panel =>
    runId !== null && (!running || chartSupportsLive(panel.type))), [localPanels, running, runId])
  const data = useMemo(() => {
    if (!loadingPanels.some(panel => chartRawOutputs(panel).some(name => scatterXNames.includes(name)))) return null
    let local = chartData.get(page)
    if (!local) {
      local = createPageChartData()
      chartData.set(page, local)
    }
    return local
  }, [chartData, page, loadingPanels, scatterXNames, dataVersion])
  const requestedNames = useMemo(() => [...new Set(loadingPanels.flatMap(chartRawOutputs))]
    .filter(name => scatterXNames.includes(name)), [loadingPanels, scatterXNames])
  const requestedKey = useMemo(() => JSON.stringify([...requestedNames].sort()), [requestedNames])
  const latestRowCountRef = useRef(rowCount)
  latestRowCountRef.current = rowCount
  const [loadGeneration, setLoadGeneration] = useState(0)
  const loaderActiveRef = useRef<object | null>(null)
  const statisticalRequests = useMemo(() => runId === null ? [] : localPanels.filter(panel =>
    !running && panel.outputs.every(name => numericNames.includes(name)))
    .map(panel => ({ panel, key: statisticalRequestKey(runId, panel) }))
    .filter((item): item is { panel: ChartPanel; key: string } => item.key !== null),
  [localPanels, numericNames, runId, running])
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
    if (outputs.length === 0) {
      chartData.delete(page)
      loaderActiveRef.current = null
      return
    }

    let cancelled = false
    let caughtUp = false
    const token = {}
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
          const groups = chartLoadGroups(local, outputs, target, CHART_SERIES_CHUNK_ROWS)
          if (groups.length === 0) {
            caughtUp = true
            break
          }
          let progressed = false
          for (const { startRow, names, limit } of groups) {
            if (cancelled) break
            if (!names.every(name => local.length(name) === startRow)) return
            const response = await invoke<ChartSeriesResponse>('get_last_run_chart_series', {
              runId, page, outputs: names, startRow, limit,
            })
            if (cancelled || response.run_id !== runId || response.page !== page || response.start_row !== startRow) {
              return
            }
            const tails = names.map(name => response.series[name])
            if (tails.some(tail => !Array.isArray(tail))) return
            const tailLength = tails[0].length
            if (tailLength === 0 || tails.some(tail => tail.length !== tailLength)) return
            if (!names.every(name => local.length(name) === startRow)) return
            for (let index = 0; index < names.length; index++) {
              if (!local.append(names[index], startRow, tails[index])) return
            }
            setDataVersion(version => version + 1)
            progressed = true
          }
          if (!progressed) break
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

    void runLoader().catch(() => {})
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
      {localPanels.map((panel) => {
        const target = portalSlots.get(panel.id)
        if (!target) return null
        const waiting = running && !chartSupportsLive(panel.type)
        const selectedOutputs = panel.outputs.filter(name => numericNames.includes(name))
        const visiblePanel = selectedOutputs.length === panel.outputs.length ? panel : { ...panel, outputs: selectedOutputs }
        const xOutput = panel.type === 'scatter'
          ? outputs.find(output => output.name === panel.scatterXOutput) : undefined
        const xTimeFormat = xOutput?.value.source === xOutput?.time_format?.kind ? xOutput?.time_format : undefined
        const statisticKey = runId === null ? null : statisticalRequestKey(runId, visiblePanel)
        const statisticState = statistical[panel.id]
        const statisticReady = statisticKey !== null && statisticState?.key === statisticKey && !!statisticState.response
        const isStatistical = panel.type === 'histogram' || panel.type === 'boxplot'
        const analysisReady = runId !== null && !waitingForRunData && (isStatistical ? statisticReady : panel.type === 'line' ||
          (data !== null && data.commonLength(chartRequiredOutputs(visiblePanel)) >= rowCount))
        const enoughOutputs = panel.type !== 'combo' || selectedOutputs.length >= 2
        const required = minimumChartOutputs(panel.type)
        const needsPage = definitionOutputs !== undefined && editNames.length < required
        const alternatePages = needsPage ? (definitionPages ?? []).map(item => ({
          name: item.name, names: definitionNumericNames(item.outputs),
        })).filter(item => item.names.length >= required) : []
        const unavailableRunData = definitionOutputs !== undefined &&
          (selectedOutputs.length !== panel.outputs.length ||
            (panel.type === 'scatter' && panel.scatterXOutput !== null && !scatterXNames.includes(panel.scatterXOutput)))
        return createPortal(<ChartPanelView panel={panel} panels={panels} onPanelsChange={onPanelsChange}
          charts={plots.current} numericNames={editNames} timestampNames={editTimestampNames} outputs={definitionOutputs ?? outputs}
          templateDefinition={templateDefinition}
          expandRequest={locate?.id === panel.id ? locate.sequence : undefined}
          running={running} hasRows={rowCount > 0} onSavingChange={onSavingChange}
          canExport={!waiting && !unavailableRunData && selectedOutputs.length > 0 && analysisReady && enoughOutputs}>
          <fieldset className="result-chart-outputs" disabled={waiting}>
            <legend>{t("resultChart.outputs")}</legend>
            {needsPage && <p role="status">{t("resultChart.sourceUnavailable")}</p>}
            {alternatePages.length > 0 && <label>{t("backgroundChartPanel.reassignSource")}<select value="" onChange={event => {
              const next = alternatePages.find(item => item.name === event.target.value)
              if (!next) return
              const title = panel.type === 'histogram' && panel.xAxis.title === panel.outputs[0] ? next.names[0]
                : panel.type === 'scatter' && panel.xAxis.title === (panel.scatterXOutput ?? 'Iteration') ? 'Iteration' : panel.xAxis.title
              onPanelsChange(panels.map(item => item.id === panel.id ? { ...item, page: next.name,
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
            {definitionOutputs !== undefined && panel.outputs.filter(name => !editNames.includes(name)).map(name => <div key={name}>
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
              data={data ?? EMPTY_DATA} numericNames={numericNames} charts={plots.current}
              statistical={isStatistical ? statisticState?.response : undefined}
              changeSettings={changeSettings} fitData={fitData} xTimeFormat={xTimeFormat} />
          )}
        </ChartPanelView>, target, panel.id)
      })}
    </div>
}
