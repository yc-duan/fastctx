// Claude Code 2.1.333 added delivery of a plugin prompt at the next
// model step. For a few releases before that, append already attributed
// every note to the plugin. Give those hosts the user's words at idle.
function promptMode(version) {
  const match = /^(\d+)\.(\d+)\.(\d+)/.exec(version?.base ?? version?.version ?? '')
  if (!match) return 'idle'
  const [major, minor, patch] = match.slice(1).map(Number)
  if (major > 2 || (major === 2 && (minor > 1 || (minor === 1 && patch >= 333)))) return 'step'
  return major === 2 && minor === 1 && patch >= 326 ? 'idle' : 'append'
}

// Keep a batch in one prompt. A separate session note would no longer
// speak for the person who sent the earlier messages.
function userPrompt(own) {
  const earlier = own.slice(0, -1).map(earlierFramed)
  const last = own[own.length - 1].text
  const text = earlier.length ? [...earlier, 'The user then sent this message:\n' + last].join('\n\n') : last
  return { text: asTyped(text), asUser: true }
}

function duringTurn(context, delivery) {
  return delivery.as_user === true && delivery.along === undefined && !afterStop(context, delivery)
}

// A prompt can wait for the hook that asked for the next look. Submit
// outside the hook and leave the inbox and stop channel free meanwhile.
function promptAtStep($, context) {
  if (context.promptMode !== 'step' || context.promptScheduled || context.closed || !context.busy ||
      waiting(context) || !context.held.some((delivery) => duringTurn(context, delivery))) return
  context.promptScheduled = true
  $.clock.after(0, () => {
    context.promptScheduled = false
    void promptDuringTurn($, context).catch((error) => {
      worldFailure($, 'running prompt', error)
      retry($, context)
    })
  })
}

async function promptDuringTurn($, context) {
  if (context.closed || !context.busy || waiting(context) || context.turn === context.stopped) return
  const own = context.held.filter((delivery) => duringTurn(context, delivery))
  if (own.length === 0) return
  const prompt = { ...userPrompt(own), wait: false }
  for (const delivery of own) context.held.splice(context.held.indexOf(delivery), 1)
  const back = await submit($, context, own, prompt)
  if (back.length > 0) {
    context.held.unshift(...back)
    retry($, context)
  } else if (context.busy) {
    promptAtStep($, context)
  } else if (context.held.length && !waiting(context)) {
    await look($, context)
  }
}

// A prompt may enter through the delivery door, or start another turn
// after an interruption. Only the committed main-loop row distinguishes
// those cases. Queue entries alone do not mean that the model got it.
async function promptKept($, context, e, message) {
  if (e.origin?.kind !== 'plugin' || e.origin.name !== $.plugin.name || !context.accepted.length) return
  if (e.door === 'prompt') {
    context.entered += 1
    return
  }
  if (e.door !== 'delivery' || e.origin.asUser !== true || message.type !== 'attachment' ||
      message.name !== 'queued_command' || !context.busy || context.turn === null) return
  const deliveries = context.accepted.shift()
  for (const delivery of deliveries) context.since.delete(delivery.id)
  await submitted($, context, deliveries, context.turn)
  promptAtStep($, context)
}
