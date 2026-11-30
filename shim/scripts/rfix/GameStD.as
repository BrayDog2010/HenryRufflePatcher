package rfix
{
   import flash.utils.ByteArray;

   // Bound by the patcher (SymbolClass) to the packed data of this game inside
   // Henry.swf; turned into a playable game with Loader.loadBytes() when played.
   public class GameStD extends ByteArray
   {
      public function GameStD()
      {
         super();
      }
   }
}
