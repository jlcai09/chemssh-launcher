type DisposalResult = 'done' | 'no-listener' | 'pending'
type FrameMessenger = Pick<Window, 'postMessage'>

export function requestFrameDisposal(
  frame: FrameMessenger,
  origin: string,
  acknowledgementMS = 2000,
  cleanupMS = 15000,
): Promise<DisposalResult> {
  return new Promise(resolve => {
    const channel = new MessageChannel()
    let accepted = false
    let timer: ReturnType<typeof setTimeout>
    const finish = (result: DisposalResult) => {
      clearTimeout(timer)
      channel.port1.close()
      resolve(result)
    }
    channel.port1.onmessage = event => {
      if (event.data === 'started' && !accepted) {
        accepted = true
        clearTimeout(timer)
        timer = setTimeout(() => finish('pending'), cleanupMS)
      } else if (event.data === 'done' && accepted) {
        finish('done')
      } else if (event.data === 'failed') {
        finish('pending')
      }
    }
    timer = setTimeout(() => finish('no-listener'), acknowledgementMS)
    try {
      frame.postMessage({ type: 'chemssh-shell:dispose-tab' }, origin, [channel.port2])
    } catch {
      channel.port2.close()
      finish('pending')
    }
  })
}

export function acknowledgeFrameDisposal(port: MessagePort, cleanup: () => Promise<void>) {
  port.postMessage('started')
  void Promise.resolve().then(cleanup).then(
    () => port.postMessage('done'),
    () => port.postMessage('failed')
  ).finally(() => port.close())
}
