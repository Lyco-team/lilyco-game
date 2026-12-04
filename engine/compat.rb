# Ruby-side adapter for the three RGSS generations supported by mkxp-z.
# RPG Maker XP (RGSS1) uses a global $scene and $game_temp.message_text;
# VX/VX Ace use SceneManager and $game_message. Everything else in the bridge
# goes through LilycoGame.scene / .message, so no game script is patched here.
module LilycoCompat
  module_function

  # Where this run keeps its request/reply files. The environment variable is
  # what the desktop launcher sets; the Android launcher only knows the
  # absolute path of the scripts it extracted, so fall back to this file's own
  # directory, which is always the session directory.
  def session
    ENV['LILYCO_GAME_SESSION'] || __dir__
  end

  def scene
    return SceneManager.scene if defined?(SceneManager) && SceneManager.respond_to?(:scene)
    $scene
  end

  # RPG Maker XP has no Scene_Base; every scene descends from Scene.
  def scene_base
    return Scene_Base if defined?(Scene_Base)
    Scene
  end

  # Games differ in which classes they define, so `value.is_a?(Scene_Map)`
  # raises NameError on the generations that lack the class. This answers the
  # same question without ever touching a missing constant.
  def kind?(value, name)
    Object.const_defined?(name) && value.is_a?(Object.const_get(name))
  end

  # Same guard for a method that only some generations define.
  def respond?(value, method)
    !value.nil? && value.respond_to?(method)
  end

  # Queues a patch that needs constants the game defines. When the bridge is
  # loaded outside mkxp-z (unit tests, consoles) there is no bootstrap to queue
  # into, so the patch is attempted once and a missing class is not an error.
  def hook(label, &block)
    return LilycoGame::Bootstrap.hook(label, &block) if defined?(LilycoGame::Bootstrap)
    begin
      block.call
    rescue NameError, NoMethodError
      nil
    end
  end

  def goto(scene_class)
    if defined?(SceneManager) && SceneManager.respond_to?(:goto)
      SceneManager.goto(scene_class)
    else
      $scene = scene_class.new
    end
    nil
  end

  def exit
    return SceneManager.exit if defined?(SceneManager) && SceneManager.respond_to?(:exit)
    $scene = nil
    nil
  end

  def message_busy?
    return $game_message.busy? if defined?($game_message) && $game_message.respond_to?(:busy?)
    return !message_text.to_s.empty? if defined?($game_temp)
    false
  end

  def message_choice?
    return $game_message.choice? if defined?($game_message) && $game_message.respond_to?(:choice?)
    return !($game_temp&.choices || []).empty? if defined?($game_temp)
    false
  end

  def message_text
    return $game_message.all_text if defined?($game_message) && $game_message.respond_to?(:all_text)
    return $game_temp.message_text.to_s if defined?($game_temp)
    ''
  end

  def message_choices
    return Array($game_message.choices) if defined?($game_message) && $game_message.respond_to?(:choices)
    return Array($game_temp&.choices) if defined?($game_temp)
    []
  end

  def input_digits
    return $game_message.num_input_digits_max if defined?($game_message) && $game_message.respond_to?(:num_input_digits_max)
    return $game_temp&.num_input_digits_max if defined?($game_temp)
    0
  end
end
