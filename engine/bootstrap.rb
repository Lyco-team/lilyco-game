# Injects the bridge into the running game, for all three RGSS generations.
#
# mkxp-z runs `postloadScript` for RGSS3 only, so RGSS1 and RGSS2 games never
# reach it. This file is loaded from the preload side instead, where mkxp-z has
# already defined Input and Graphics but the game's own scripts are still to
# come. It therefore:
#
#   1. loads the bridge files on the first `Input.update`, which only happens
#      once the game's script table has finished loading;
#   2. attaches every hook that extends a class the *game* defines, retrying
#      each frame until those classes exist.
#
# A game that never defines a class keeps its hook pending, so the bridge
# degrades to the operations that only need Input and Graphics.
module LilycoGame
  module Bootstrap
    RETRY_WARNING = 600
    # Loaded in this order: the adapter first, then the bridge itself.
    FILES = %w[compat.rb bridge.rb semantic.rb scene_controls.rb trainer.rb live.rb].freeze

    @hooks = []
    @loaded = []
    @failures = 0
    @warned = false
    @root = ENV['LILYCO_GAME_SESSION'] || __dir__
    @scripts = FILES.map { |name| File.join(@root, name) }

    class << self
      # Queues a patch that needs constants the game defines.
      def hook(label, &block)
        @hooks << [label, block]
      end

      def attach
        load_scripts
        load_hooks
      end

      def load_scripts
        until @scripts.empty?
          path = @scripts.first
          begin
            load path
            @scripts.shift
          rescue ScriptError, StandardError => error
            # Keep the file queued so the next frame can retry it.
            fail_once("script #{File.basename(path)}", error)
            return
          end
        end
      end

      def load_hooks
        return if @hooks.empty?
        @hooks.reject! do |(label, block)|
          begin
            block.call
            @loaded << label
            true
          rescue NameError, NoMethodError => error
            fail_once(label, error)
            false
          end
        end
        @failures = 0 if @hooks.empty?
      end

      def loaded
        @loaded.dup
      end

      def pending
        @hooks.map { |(label, _block)| label }
      end

      private

      def fail_once(label, error)
        @failures += 1
        return if @warned || @failures < RETRY_WARNING
        @warned = true
        warn "Lilyco Game: waiting to attach #{label} (#{error.class}: #{error.message})"
      end
    end
  end
end

# The single Input wrapper: it attaches the bridge once the game's scripts are
# loaded, then hands every frame to the bridge.
module Input
  class << self
    alias_method :lilyco_original_update, :update

    def update
      LilycoGame::Bootstrap.attach
      lilyco_original_update
      LilycoGame.tick if LilycoGame.respond_to?(:tick)
    end
  end
end
