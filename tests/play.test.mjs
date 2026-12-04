import {test} from "node:test";
import assert from "node:assert/strict";
import {controllerInput, controllerLayout, directionalSources} from "../web/play.js";

function pad({axes = [0, 0], presses = [], mapping = "standard"} = {}) {
  return {axes, mapping, buttons:Array.from({length:17}, (_, index) => ({pressed:presses.includes(index)}))};
}

test("controller directions prefer the D-pad and use stick hysteresis", () => {
  assert.deepEqual(controllerInput(pad({axes:[.53, 0]})), {direction:null, pressed:[]});
  assert.equal(controllerInput(pad({axes:[.62, 0]})).direction, "right");
  assert.equal(controllerInput(pad({axes:[.47, 0]}), "right").direction, "right");
  assert.equal(controllerInput(pad({axes:[.22, 0]}), "right").direction, null);
  assert.equal(controllerInput(pad({axes:[-.4, -.82]})).direction, "up");
  assert.deepEqual(controllerInput(pad({axes:[.8, 0], presses:[13, 0, 1, 9]})),
    {direction:"down", pressed:["confirm", "cancel", "menu"]});
  assert.deepEqual(controllerInput(pad({mapping:"", presses:[0, 13]})), {direction:null, pressed:[]});
  assert.deepEqual(controllerLayout("DualSense"), ["×", "○", "Options"]);
  assert.deepEqual(controllerLayout("Nintendo Switch Pro Controller"), ["B", "A", "+"]);
});

test("releasing a controller restores a direction still held by keyboard", () => {
  const events = [];
  const input = directionalSources(key => events.push(key));
  input.set("keyboard", "left");
  input.set("gamepad", "up");
  input.set("gamepad", "up");
  input.set("gamepad", null);
  input.set("stage", "down");
  input.set("keyboard", null);
  input.clear();
  assert.deepEqual(events, ["left", "up", "left", "down", "down", null]);
});
