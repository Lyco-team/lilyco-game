module LilycoBlackSouls
  DIRECTIONS = { 'down' => 2, 'left' => 4, 'right' => 6, 'up' => 8 }.freeze
  def self.snapshot
    {}
  end
end

module SceneManager
  class << self
    attr_accessor :scene
  end
end

class Scene_Map
end

class Scene_Battle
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

require_relative '../engine/semantic'

semantic = LilycoBlackSouls::Semantic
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

puts 'Semantic battle selection, stale handles, save protection and event pagination passed.'
