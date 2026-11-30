package rfix
{
   import flash.display.DisplayObject;
   import flash.events.Event;
   import flash.events.IOErrorEvent;
   import flash.net.URLRequest;
   import flash.system.LoaderContext;
   import flash.utils.ByteArray;
   import flash.utils.setTimeout;

   // Stand-in for flash.display.Loader in the collection's Main class (the patcher
   // points Main's "new Loader()" here). Instead of loading HenryFtC/HenryCtM/HenryCtM2
   // at startup, it loads each one only when that game is started, which saves a lot
   // of memory in Ruffle.
   public class Loader extends flash.display.Loader
   {
      private static var lastDeferred:rfix.Loader = null;

      private var request:URLRequest = null;
      private var context:LoaderContext = null;
      private var inner:flash.display.Loader = null;
      private var proxy:LazyContent = null;
      private var ready:Boolean = false;
      private var waiting:Array = [];

      public function Loader()
      {
         super();
      }

      override public function load(request:URLRequest, context:LoaderContext = null) : void
      {
         this.request = request;
         this.context = context;
         this.proxy = new LazyContent(this);
         // Main shows the title screen when all its loaders report COMPLETE and have
         // content. Report it once (from the last loader) on the next tick.
         lastDeferred = this;
         var self:rfix.Loader = this;
         // (LoaderInfo won't let us dispatch COMPLETE ourselves, so the last loader
         // loads a tiny empty SWF, which fires a real COMPLETE.)
         setTimeout(function():void
         {
            if(lastDeferred == self)
            {
               lastDeferred = null;
               self.loadBytes(emptySwf());
               GameFiles.autoStartFromFlashvars();
            }
         },0);
      }

      override public function get content() : DisplayObject
      {
         if(ready)
         {
            return inner.content;
         }
         if(proxy != null)
         {
            return proxy;
         }
         return super.content;
      }

      // A valid, empty 31-byte SWF (one blank frame).
      private static function emptySwf() : ByteArray
      {
         var b:ByteArray = new ByteArray();
         var bytes:Array = [70,87,83,10,31,0,0,0,120,0,5,95,0,0,15,160,0,0,24,1,0,68,17,8,0,0,0,64,0,0,0];
         for each(var v:int in bytes)
         {
            b.writeByte(v);
         }
         b.position = 0;
         return b;
      }

      public function get isLoaded() : Boolean
      {
         return ready;
      }

      // Runs cb once the real file is loaded (starting the load if needed).
      public function whenLoaded(cb:Function, failed:Function = null) : void
      {
         if(ready)
         {
            cb();
            return;
         }
         waiting.push({"ok":cb,"fail":failed});
         if(inner != null)
         {
            return;
         }
         trace("[rfix] loading " + request.url + " on demand");
         inner = new flash.display.Loader();
         inner.contentLoaderInfo.addEventListener(Event.COMPLETE,function(e:Event):void
         {
            ready = true;
            var w:Array = waiting;
            waiting = [];
            for each(var o:Object in w)
            {
               o.ok();
            }
         });
         inner.contentLoaderInfo.addEventListener(IOErrorEvent.IO_ERROR,function(e:IOErrorEvent):void
         {
            trace("[rfix] couldn't load " + request.url + ": " + e.text);
            var w:Array = waiting;
            waiting = [];
            inner = null;
            for each(var o:Object in w)
            {
               if(o.fail != null)
               {
                  o.fail();
               }
            }
         });
         inner.load(request,context);
      }
   }
}
