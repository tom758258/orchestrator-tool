import { useI18n } from './i18n/I18nProvider'
import type { ReactNode } from 'react'
import FailureDetails from './FailureDetails'
import { allWorkflowSteps, type RunMetadataDto } from './workflow'
import type { ExecutionMode } from './executionMode'
import type { WorkflowDraft } from './templateDraft'

type Props = {
  workflowDraft: WorkflowDraft
  workflowBusy: boolean
  toolConfigBusy: string | null
  loading: boolean
  chartThresholdInvalid: boolean
  executionMode: ExecutionMode
  validationStatus: 'idle' | 'validating' | 'valid'
  validationError: string | null
  runStatus: 'idle' | 'running'
  runningText: string
  runError: string | null
  displayedRun: Pick<RunMetadataDto, 'status' | 'error' | 'powers_cleanup' | 'wavegen_cleanup' | 'electronicload_cleanup'> | null
  showLastRunError: boolean
  livePreflight: { status: string; blocked: boolean; errors: string[] }
  liveStartError: string | null
  validateDraft: () => void
  runSelectedMode: () => void
  stopControls: ReactNode
  stopFeedback: ReactNode
}

export default function WorkflowRunSummary({
  workflowDraft, workflowBusy, toolConfigBusy, loading, chartThresholdInvalid,
  executionMode, validationStatus, validationError, runStatus, runningText, runError,
  displayedRun, showLastRunError, livePreflight, liveStartError, validateDraft, runSelectedMode,
  stopControls, stopFeedback,
}: Props) {
  const { t } = useI18n()
  return (
    <>
      <div className="workflow-summary-header">
        <dl className="workflow-details">
          <div className="detail-row">
            <dt className="detail-label">{t("workflowRunSummary.template")}</dt>
            <dd className="detail-value">{workflowDraft.name}</dd>
          </div>
          <div className="detail-row">
            <dt className="detail-label">{t("workflowRunSummary.steps")}</dt>
            <dd className="detail-value">{allWorkflowSteps(workflowDraft.workflow.steps).length}</dd>
          </div>
        </dl>
        <div className="workflow-actions">
          <button
            className="action-button"
            type="button"
            onClick={() => void validateDraft()}
            disabled={workflowBusy}
          >
            {validationStatus === 'validating' ? t("workflowRunSummary.validating") : t("workflowRunSummary.validate")}
          </button>
          <button
            className="action-button action-button-primary"
            type="button"
            onClick={() => void runSelectedMode()}
            disabled={workflowBusy || toolConfigBusy !== null || loading || chartThresholdInvalid || livePreflight.blocked}
          >
            {t("workflowRunSummary.run")}{executionMode === 'simulate' ? t("workflowRunSummary.simulation") : t("workflowRunSummary.live")}
          </button>
          {stopControls}
        </div>
      </div>
      {stopFeedback}
      {executionMode === 'live' && livePreflight.status === 'checking' && <p role="status">{t("workflowRunSummary.livePreflightChecking")}</p>}
      {executionMode === 'live' && livePreflight.status === 'passed' && <p className="validation-success" role="status">{t("workflowRunSummary.livePreflightPassed")}</p>}
      {executionMode === 'live' && livePreflight.status === 'failed' && <div className="error" role="alert">
        <p>{t("workflowRunSummary.livePreflightFailedLiveRunHasNotStarted")}</p>
        {livePreflight.errors.map((error, index) => <p key={index}>{error}</p>)}
      </div>}
      {executionMode === 'live' && liveStartError && <div className="error" role="alert">
        <p>{t("workflowRunSummary.liveRunDidNotStart")}</p><FailureDetails message={liveStartError} />
      </div>}
      {runStatus === 'running' && <p role="status">{runningText}</p>}
      {displayedRun?.status === 'stopped' && <p role="status">{t("workflowRunSummary.runStopped")}</p>}
      {displayedRun?.powers_cleanup?.map(cleanup => <div key={cleanup.instance}>
        <p role={cleanup.failure ? 'alert' : 'status'}>{cleanup.instance} · {t(cleanup.mode === 'simulate' ? 'workflowRunSummary.simulation' : 'workflowRunSummary.live')} · {t(cleanup.mode === 'simulate' && !cleanup.failure
          ? 'workflowRunSummary.powersSimulated' : cleanup.output_off_confirmed === true ? 'workflowRunSummary.powersOffConfirmed' : (cleanup.output_off_confirmed === false || cleanup.outputs.length > 0) ? 'workflowRunSummary.powersOffUnconfirmed' : 'workflowRunSummary.powersNoReadback')}</p>
        {cleanup.outputs.map(output => <p key={output.channel}>CH{output.channel} · {output.enabled ? 'ON' : 'OFF'}</p>)}
        {cleanup.mode === 'live' && <p>{t(cleanup.instrument_errors === null ? 'workflowRunSummary.powersDiagnosticsUnavailable' : 'workflowRunSummary.powersDiagnosticsRead')}</p>}
        {cleanup.instrument_errors?.map((error, index) => <p key={index} className="run-result-message">{error}</p>)}
        {cleanup.failure && <FailureDetails message={cleanup.failure} />}
      </div>)}
      {displayedRun?.wavegen_cleanup?.map(cleanup => <div key={cleanup.instance + '/' + cleanup.output}>
        <p role={cleanup.failure ? 'alert' : 'status'}>{cleanup.instance} · {cleanup.output} · {t(cleanup.failure
          ? 'wave.cleanupUnconfirmed' : cleanup.off_confirmed ? 'wave.cleanupConfirmed' : 'wave.cleanupNotRequired')}</p>
        {cleanup.failure && <FailureDetails message={cleanup.failure} />}
      </div>)}
      {displayedRun?.electronicload_cleanup?.map(cleanup => <div key={cleanup.instance}>
        <p role={cleanup.failure ? 'alert' : 'status'}>{cleanup.instance}: {t(cleanup.failure
          ? 'load.cleanupUnconfirmed' : cleanup.off_confirmed ? 'load.cleanupConfirmed' : 'load.cleanupNotRequired')}</p>
        {cleanup.failure && <FailureDetails message={cleanup.failure} />}
      </div>)}

      {validationStatus === 'valid' && (
        <p className="validation-success" role="status">
          {t("workflowRunSummary.valid")}</p>
      )}

      {validationError && (
        <p className="error" role="alert">
          {t("workflowRunSummary.validationFailed")}{validationError}
        </p>
      )}

      {runError && (
        <div className="error" role="alert">
          <p className="failure-run-title">{t("workflowRunSummary.runFailed")}</p>
          <FailureDetails message={runError} />
        </div>
      )}
      {showLastRunError && displayedRun?.status === 'failed' && displayedRun.error && displayedRun.error !== runError && (
        <div className="error" role="alert">
          <p className="failure-run-title">{t("workflowRunSummary.runFailed")}</p>
          <FailureDetails message={displayedRun.error} />
        </div>
      )}
    </>
  )
}
