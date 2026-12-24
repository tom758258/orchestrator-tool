import { fireEvent, render, screen } from '@testing-library/react'
import { expect, test, vi } from 'vitest'
import type { ComponentProps } from 'react'
import WorkflowRunSummary from '../src/WorkflowRunSummary'

const defaults: ComponentProps<typeof WorkflowRunSummary> = {
  workflowDraft: { name: 'Example', tool_instances: [], workflow: { interaction: { enabled: false, max_active_command_status: 4096, buffer: { enabled: false, mode: 'fifo', overflow_policy: 'fail-run' } }, steps: [] } },
  workflowBusy: false, toolConfigBusy: null, loading: false, chartThresholdInvalid: false,
  executionMode: 'simulate', validationStatus: 'idle', validationError: null,
  runStatus: 'idle', runningText: 'Running…', runError: null, displayedRun: null, showLastRunError: true,
  livePreflight: { status: 'passed', blocked: false, errors: [] }, liveStartError: null,
  validateDraft: () => {}, runSelectedMode: () => {}, stopControls: null, stopFeedback: null,
}

test('summary gates actions while loading, configuring tools or validating', () => {
  const validateDraft = vi.fn(), runSelectedMode = vi.fn()
  const props = { ...defaults, validateDraft, runSelectedMode }
  const view = render(<WorkflowRunSummary {...props} />)
  fireEvent.click(screen.getByRole('button', { name: 'Validate' }))
  fireEvent.click(screen.getByRole('button', { name: 'Run Simulation' }))
  expect(validateDraft).toHaveBeenCalledTimes(1)
  expect(runSelectedMode).toHaveBeenCalledTimes(1)
  for (const gate of [{ loading: true }, { toolConfigBusy: 'meters' }, { workflowBusy: true }]) {
    view.rerender(<WorkflowRunSummary {...props} {...gate} />)
    const run = screen.getByRole('button', { name: 'Run Simulation' }) as HTMLButtonElement
    expect(run.disabled).toBe(true)
    expect((screen.getByRole('button', { name: 'Validate' }) as HTMLButtonElement).disabled).toBe('workflowBusy' in gate)
    fireEvent.click(run)
  }
  expect(runSelectedMode).toHaveBeenCalledTimes(1)
  view.rerender(<WorkflowRunSummary {...props} workflowBusy validationStatus="validating" />)
  expect((screen.getByRole('button', { name: 'Validating…' }) as HTMLButtonElement).disabled).toBe(true)
})

test('summary preserves raw diagnostics and displays a shared run failure only once', () => {
  const error = 'invalid Powers arguments: channel must be a positive integer'
  const view = render(<WorkflowRunSummary {...defaults} runError={error} displayedRun={{ status: 'failed', error }} />)
  expect(screen.getAllByRole('alert')).toHaveLength(1)
  expect(screen.getByText(error)).toBeTruthy()
  expect(screen.getByText('Technical details')).toBeTruthy()
  expect(screen.getByText('This operation was not valid or supported with the current settings.')).toBeTruthy()
  view.rerender(<WorkflowRunSummary {...defaults} executionMode="live" liveStartError="Resource changed" />)
  expect(screen.getByText('Live run did not start')).toBeTruthy()
  expect(screen.getByText('Resource changed')).toBeTruthy()
  expect(screen.queryByText('Run failed')).toBeNull()
})

test('successful cleanup with nonempty diagnostics', () => {
  const instance={instance:'ps1',mode:'live' as const,output_off_confirmed:true,outputs:[{channel:1,enabled:false}],instrument_errors:['-222,"Data out of range"'],failure:null}
  const view=render(<WorkflowRunSummary {...defaults} displayedRun={{status:'succeeded',error:null,powers_cleanup:[instance]}} />)
  expect(screen.getByText('-222,"Data out of range"')).toBeTruthy()
  expect(screen.getByText('Diagnostics read')).toBeTruthy()
  expect(screen.getByText(/Output OFF confirmed/)).toBeTruthy()
  expect(view.container.textContent).not.toMatch(/operation .*failed|failed during|operation was not valid/i)
  expect(screen.queryByText('Technical details')).toBeNull()
})
test('partial readback with unknown overall confirmation', () => {
  const instance={instance:'ps2',mode:'live' as const,output_off_confirmed:null,outputs:[{channel:1,enabled:false}],instrument_errors:null,failure:'safe off unconfirmed'}
  const view=render(<WorkflowRunSummary {...defaults} displayedRun={{status:'failed',error:'safe off unconfirmed',powers_cleanup:[instance]}} />)
  expect(view.container.textContent).not.toMatch(/no output readback/i)
  expect(screen.getByText(/Output OFF unconfirmed/)).toBeTruthy()
  expect(screen.getByText('CH1 · OFF')).toBeTruthy()
  expect(screen.getByText('Diagnostics unavailable')).toBeTruthy()
  view.rerender(<WorkflowRunSummary {...defaults} displayedRun={{status:'failed',error:null,powers_cleanup:[{...instance,outputs:[]}]}} />)
  expect(screen.getByText(/No output readback/)).toBeTruthy()
  expect(screen.queryByText('CH1 · OFF')).toBeNull()
})
