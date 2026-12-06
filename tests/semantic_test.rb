module LilycoGame
  DIRECTIONS = { 'down' => 2, 'left' => 4, 'right' => 6, 'up' => 8 }.freeze
  def self.snapshot
    {}
  end

  def self.with_pulse(key)
    @pulse = key
    yield
  ensure
    @pulse = nil
  end

  def self.pulse
    @pulse
  end
end

module SceneManager
  class << self
    attr_accessor :scene
  end
end

class Scene_Base
end

class Scene_Map < Scene_Base
end

class Scene_Battle < Scene_Base
  attr_reader :command
  def initialize
    @command = Window_Selectable.new
  end
end

class Scene_Save
  attr_reader :saved
  def initialize
    @index = 0
    @savefile_windows = Array.new(2)
    @saved = []
  end

  def on_savefile_ok
    @saved << @index
  end
end

class Scene_Load
end

class Scene_Name
end

module DataManager
  def self.load_header(index)
    {} if index.zero?
  end
end

class Window_Message
end

class Window_Selectable
  attr_reader :index, :accepted

  def initialize
    @list = [{ name: 'Attack', symbol: :attack, enabled: true }]
    @index = 0
  end

  def item_max = @list.length
  def disposed? = false
  def visible = true
  def active = true
  def open? = true
  def ok_enabled? = true
  def cancel_enabled? = true
  def current_item_enabled? = true

  def select(index)
    @index = index
  end

  def process_ok
    @accepted = @index
  end
end

class Scene_Igr < Scene_Base
  attr_reader :page
  def initialize
    @page = 0
    @igr_window = Object.new
  end

  def page_plus
    @page += 1
  end
end

class LargeWindow < Window_Selectable
  def initialize
    super
    @list = Array.new(300) do |index|
      { name: "Option #{index}", symbol: :large_list, enabled: true }
    end
  end
end

class ArrayScene < Scene_Base
  def initialize
    @tabs = [LargeWindow.new]
  end
end

require_relative '../engine/compat'
require_relative '../engine/semantic'
require_relative '../engine/scene_controls'

semantic = LilycoGame::Semantic
def check(value)
  raise "semantic regression at #{caller.first}" unless value
end

SceneManager.scene = Scene_Battle.new
window = semantic.observation.fetch('windows').first
option = window.fetch('options').first
check(option.fetch('code') == 'attack')
check(!semantic.act('action' => 'select', 'window' => 'stale', 'option' => option.fetch('id')).fetch('accepted'))
check(semantic.act('action' => 'select', 'window' => window.fetch('id'), 'option' => option.fetch('id')).fetch('accepted'))
check(SceneManager.scene.command.accepted == 0)

SceneManager.scene = Scene_Save.new
window = semantic.observation.fetch('windows').first
occupied, empty = window.fetch('options')
check(!semantic.act('action' => 'select', 'window' => window.fetch('id'), 'option' => occupied.fetch('id')).fetch('accepted'))
check(SceneManager.scene.saved.empty?)
check(semantic.act('action' => 'select', 'window' => window.fetch('id'), 'option' => empty.fetch('id')).fetch('accepted'))
check(SceneManager.scene.saved == [1])

EventCommand = Struct.new(:code, :indent, :parameters)
class Interpreter
  attr_reader :event_id
  def initialize
    @event_id = 4
    @index = 3
    @list = Array.new(33) { EventCommand.new(111, 1, [12, 'condition']) }
  end

  def running? = true
end
$game_map = Struct.new(:map_id, :interpreter).new(7, Interpreter.new)
page = semantic.event_commands('offset' => 0)
check(page.values_at('map_id', 'event_id', 'cursor', 'total', 'next') == [7, 4, 3, 33, 32])
check(page.fetch('items').first.values_at('code', 'indent', 'parameters') == [111, 1, [12, 'condition']])
check(semantic.event_commands('offset' => 32).fetch('next').nil?)

SceneManager.scene = Scene_Igr.new
control = semantic.observation.fetch('controls').first
check(control.fetch('code') == 'next_history_page')
check(!semantic.act('action' => 'invoke', 'control' => 'page_plus').fetch('accepted'))
check(semantic.act('action' => 'invoke', 'control' => control.fetch('id')).fetch('accepted'))
check(SceneManager.scene.page == 1)
check(semantic.scene_inventory.fetch('scenes').any? { |scene| scene.fetch('family') == 'history' && scene.fetch('active') })

SceneManager.scene = ArrayScene.new
window = semantic.observation.fetch('windows').first
check(window.fetch('next') == 256)
page = semantic.window_page('window' => window.fetch('id'), 'offset' => 256)
entry = page.fetch('options').last
check(entry.fetch('index') == 299 && page.fetch('next').nil?)
check(semantic.act('action' => 'focus', 'window' => window.fetch('id'), 'option' => entry.fetch('id')).fetch('accepted'))
check(semantic.observation.fetch('windows').first.fetch('selected') == 299)
check(semantic.act('action' => 'select', 'window' => window.fetch('id'), 'option' => entry.fetch('id')).fetch('accepted'))

qte = { keys: [:UP, :LEFT], states: { UP: 1, LEFT: 1 }, order: true }
$game_map.interpreter.define_singleton_method(:qte_event) { qte }
response = semantic.qte_controls
check(response.size == 1 && response.first.first.fetch('code') == 'qte_up')
response.first.last.call
check(semantic.with_qte_response(qte) { LilycoGame.pulse } == :UP)
check(semantic.with_qte_response(qte) { LilycoGame.pulse }.nil?)

puts 'Semantic scene controls, battle selection, save protection, option pagination and ordered timing passed.'
