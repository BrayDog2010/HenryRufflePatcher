package rfix.desktop
{
   import flash.events.EventDispatcher;
   import flash.system.fscommand;

   // Stand-in for AIR's flash.desktop.NativeApplication.
   public class NativeApplication extends EventDispatcher
   {
      private static var _instance:NativeApplication = null;

      public function NativeApplication()
      {
         super();
      }

      public static function get nativeApplication() : NativeApplication
      {
         if(_instance == null) _instance = new NativeApplication();
         return _instance;
      }

      public function exit(errorCode:int = 0) : void
      {
         fscommand("quit");
      }
   }
}
